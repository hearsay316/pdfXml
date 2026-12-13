//! 字体。
//!
//! - `normalize_base_font_name`：把 PDF 里的缩写字体名写成正式的名字
//! - 中文字体：带中文的自由文本要照着字体的字形，把字的轮廓画进外观。
//!   进程里只找一次、读一次，因为字体文件有十几兆字节，
//!   一份文档里带中文的自由文本可能有很多条。
//!   先看环境变量 `PDFXML_CJK_FONT` 指定的文件，再按 Windows、macOS、Linux 的常见位置找。

use super::*;
use std::sync::OnceLock;
use ttf_parser::Face;

pub(in crate::pdf) fn normalize_base_font_name(font_resource: &str) -> String {
    // 有些名字是缩写。
    // 比如 `Helv` 实际表示 `Helvetica`。
    // PDF 里“资源名”和“真正的字体名”可以不是同一个东西，
    // 所以这里把常见缩写翻译成正式名字。
    match font_resource {
        "Helv" => "Helvetica".to_string(),
        "HeBo" => "Helvetica-Bold".to_string(),
        "HeOb" => "Helvetica-Oblique".to_string(),
        "HeBO" => "Helvetica-BoldOblique".to_string(),
        "Cour" => "Courier".to_string(),
        "CoBo" => "Courier-Bold".to_string(),
        "CoOb" => "Courier-Oblique".to_string(),
        "CoBO" => "Courier-BoldOblique".to_string(),
        "TiRo" => "Times-Roman".to_string(),
        "TiBo" => "Times-Bold".to_string(),
        "TiIt" => "Times-Italic".to_string(),
        "TiBI" => "Times-BoldItalic".to_string(),
        "Symb" => "Symbol".to_string(),
        "ZaDb" => "ZapfDingbats".to_string(),
        other => other.to_string(),
    }
}

/// 一份读进内存的中文字体。
struct ChineseFont {
    path: PathBuf,
    bytes: Vec<u8>,
    /// 在集合字体（`.ttc`、`.otc`）里是第几个字库。单个字体的文件是 0。
    index: u32,
}

static CHINESE_FONT: OnceLock<std::result::Result<ChineseFont, String>> = OnceLock::new();

/// 进程里第一次调用时找字体、读进内存，之后都返回那一份。
pub(in crate::pdf) fn chinese_face() -> Result<Face<'static>> {
    match CHINESE_FONT.get_or_init(|| ChineseFont::load().map_err(processing_message)) {
        Ok(font) => font.face(),
        Err(message) => Err(PdfXmlError::PdfProcessing(message.clone())),
    }
}

// 缓存里只放错误的说明，不给它带上“PDF 处理错误”的前缀，免得取出来时前缀重复。
fn processing_message(error: PdfXmlError) -> String {
    match error {
        PdfXmlError::PdfProcessing(message) => message,
        other => other.to_string(),
    }
}

impl ChineseFont {
    fn load() -> Result<Self> {
        // 先尊重外部显式指定的字体路径，再回退到各平台常见位置。
        let mut paths = Vec::new();

        if let Ok(path) = std::env::var("PDFXML_CJK_FONT") {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                paths.push(PathBuf::from(trimmed));
            }
        }

        paths.extend([
            PathBuf::from("C:/Windows/Fonts/simsun.ttc"),
            PathBuf::from("C:/Windows/Fonts/msyh.ttc"),
            PathBuf::from("C:/Windows/Fonts/simhei.ttf"),
            PathBuf::from("C:/Windows/Fonts/simkai.ttf"),
            PathBuf::from("C:/Windows/Fonts/simsunb.ttf"),
            PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
            PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
            PathBuf::from("/System/Library/Fonts/STHeiti Light.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttf"),
            PathBuf::from("/usr/share/fonts/truetype/arphic/ukai.ttc"),
            PathBuf::from("/usr/share/fonts/truetype/arphic/uming.ttc"),
        ]);

        for path in paths {
            if !path.exists() {
                continue;
            }
            info!("使用中文字体轮廓: {:?}", path);
            let bytes = fs::read(&path).map_err(|e| {
                PdfXmlError::PdfProcessing(format!("读取字体失败 {:?}: {}", path, e))
            })?;
            let index = parseable_face_index(&path, &bytes)?;
            return Ok(Self { path, bytes, index });
        }
        Err(PdfXmlError::PdfProcessing(
            "未找到可用的中文字体文件；可通过环境变量 PDFXML_CJK_FONT 指定字体路径".to_string(),
        ))
    }

    // 载入时已经确认这个序号能解析，所以这里不会失败。
    fn face(&'static self) -> Result<Face<'static>> {
        Face::parse(&self.bytes, self.index).map_err(|err| {
            PdfXmlError::PdfProcessing(format!(
                "解析中文字体失败 {:?} (face index {}): {}",
                self.path, self.index, err
            ))
        })
    }
}

// 集合字体（.ttc、.otc）里有好几个字库，不能假设要用的那个永远排在第 0 个，
// 所以从第 0 个开始试。返回第一个能解析的序号。
fn parseable_face_index(font_path: &Path, bytes: &[u8]) -> Result<u32> {
    let is_collection = font_path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttc" | "otc"))
        .unwrap_or(false);
    let max_faces = if is_collection { 8 } else { 1 };

    let mut last_error = None;
    for index in 0..max_faces {
        match Face::parse(bytes, index) {
            Ok(_) => return Ok(index),
            Err(err) => last_error = Some((index, err)),
        }
    }

    match last_error {
        Some((index, err)) => Err(PdfXmlError::PdfProcessing(format!(
            "解析中文字体失败 {:?} (face index {}): {}",
            font_path, index, err
        ))),
        None => Err(PdfXmlError::PdfProcessing(format!(
            "解析中文字体失败 {:?}",
            font_path
        ))),
    }
}
