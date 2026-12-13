//! 集成测试共用的辅助函数。
//!
//! 每个测试文件是一个单独的程序，各自写一行 `mod common;`。有的函数只在其中几个文件里用到，
//! 所以这里不因为没被用到而报警告。

#![allow(dead_code)]

use lopdf::{Dictionary, Object};
use pdfxml::{
    Annotation, FreeTextAnnotation, PdfAnnotationExporter, XfdfDocument, XfdfParseMode,
    XfdfParseOptions, XFDF_NAMESPACE,
};
use std::collections::BTreeSet;
use std::fs;
use tempfile::NamedTempFile;

// ---------- XFDF 文本 ----------

/// 一份 XFDF 文档，`body` 原样放在 `<xfdf>` 和 `</xfdf>` 之间。
pub fn xfdf(body: &str) -> String {
    format!(r##"<xfdf xmlns="{XFDF_NAMESPACE}" xml:space="preserve">{body}</xfdf>"##)
}

/// 一份只有注释的 XFDF 文档，`annots` 原样放在 `<annots>` 和 `</annots>` 之间。
pub fn annots_xml(annots: &str) -> String {
    xfdf(&format!("<annots>{annots}</annots>"))
}

/// 严格模式的选项，其余都是默认值。
pub fn strict_options() -> XfdfParseOptions {
    XfdfParseOptions {
        mode: XfdfParseMode::Strict,
        ..Default::default()
    }
}

/// 兼容模式解析，返回文档。读不了时测试直接失败。
pub fn parse(xml: &str) -> XfdfDocument {
    XfdfDocument::parse(xml).unwrap()
}

/// 严格模式解析，返回文档。输入有问题时测试直接失败。
pub fn parse_strict(xml: &str) -> XfdfDocument {
    try_parse_strict(xml).unwrap().document
}

/// 严格模式解析，结果交给测试判断：输入有问题时返回 `Err`。
pub fn try_parse_strict(xml: &str) -> pdfxml::Result<pdfxml::XfdfParseReport> {
    XfdfDocument::parse_with_options(xml, &strict_options())
}

/// `tests/fixtures/webviewer/` 下一个样例文件的路径。
pub fn fixture_path(name: &str) -> String {
    format!(
        "{}/tests/fixtures/webviewer/{}",
        env!("CARGO_MANIFEST_DIR"),
        name
    )
}

/// `tests/fixtures/webviewer/` 下一个样例文件的内容。
pub fn fixture(name: &str) -> String {
    fs::read_to_string(fixture_path(name))
        .unwrap_or_else(|error| panic!("读取样例 {name} 失败: {error}"))
}

/// 一段 XFDF 里出现的属性名和标签名，各放进一个集合。
/// 富文本正文是内嵌的 XHTML，它里面的标签和属性（xmlns、xfa:spec 等）不算。
pub fn attributes_and_tags(xml: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    // 属性值不能限定成空串：那样只有 WebViewer 自己写的那几个空属性能被扫到，检查等于没做。
    let attribute = regex::Regex::new(r#"\s([A-Za-z][\w:-]*)="[^"]*""#).unwrap();
    let tag = regex::Regex::new(r"<([A-Za-z][\w:-]*)").unwrap();
    let rich_text = regex::Regex::new(r"(?s)<contents-richtext\b.*?</contents-richtext>").unwrap();
    let body = rich_text.replace_all(xml, "");
    (
        attribute
            .captures_iter(&body)
            .map(|c| c[1].to_string())
            .collect(),
        tag.captures_iter(&body).map(|c| c[1].to_string()).collect(),
    )
}

// ---------- 模型 ----------

/// 文档里的第一条注释，它得是自由文本。
pub fn first_freetext(document: &XfdfDocument) -> &FreeTextAnnotation {
    match &document.annotations[0] {
        Annotation::FreeText(annotation) => annotation,
        _ => panic!("第一条注释应该是自由文本"),
    }
}

/// 按 `name` 属性找一条注释。
pub fn by_name<'a>(document: &'a XfdfDocument, name: &str) -> &'a Annotation {
    document
        .annotations
        .iter()
        .find(|annotation| annotation.base().name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("没有名叫 {name:?} 的注释"))
}

/// PDF 字符串按它的编码读成文字：开头是 FE FF 的是 UTF-16，其余当 UTF-8。
pub fn decode_pdf_text(bytes: &[u8]) -> String {
    if let Some(body) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        String::from_utf16(
            &body
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect::<Vec<_>>(),
        )
        .unwrap()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

// ---------- 造 PDF ----------

/// 把注释写进一个新建的 PDF，返回这个临时文件。
pub fn export_new(document: &XfdfDocument) -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    PdfAnnotationExporter::new()
        .export_to_new_pdf(document, file.path())
        .unwrap();
    file
}

/// 同 [`export_new`]，并把生成的 PDF 读成 lopdf 的文档，方便检查里面的字典和流。
pub fn exported(document: &XfdfDocument) -> (NamedTempFile, lopdf::Document) {
    let file = export_new(document);
    let pdf = lopdf::Document::load(file.path()).unwrap();
    (file, pdf)
}

/// 一条注释字典：`/Type /Annot`、`/Subtype`、固定的 `/Rect`，再加上 `entries`。
pub fn annotation(subtype: &str, entries: Vec<(&[u8], Object)>) -> Dictionary {
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"Annot".to_vec()));
    dict.set("Subtype", Object::Name(subtype.as_bytes().to_vec()));
    dict.set("Rect", vec![10.into(), 10.into(), 110.into(), 50.into()]);
    for (key, value) in entries {
        dict.set(key, value);
    }
    dict
}

/// `[r, g, b]` 写成 PDF 的颜色数组。
pub fn colors(values: [f32; 3]) -> Object {
    Object::Array(
        values
            .iter()
            .map(|value| Object::Real(*value as f64))
            .collect(),
    )
}

/// 一页的 PDF，页上挂着 `annotations`。
/// `indirect_annots` 为真时，注释数组单独放成一个对象，多数阅读器保存 PDF 时是这么写的。
pub fn pdf_with(annotations: Vec<Dictionary>, indirect_annots: bool) -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    let mut doc = lopdf::Document::with_version("1.5");
    let pages_id = doc.add_object(Dictionary::new());
    let references: Vec<Object> = annotations
        .into_iter()
        .map(|dictionary| Object::Reference(doc.add_object(dictionary)))
        .collect();
    let mut page = Dictionary::new();
    page.set("Type", Object::Name(b"Page".to_vec()));
    page.set("Parent", Object::Reference(pages_id));
    page.set("MediaBox", vec![0.into(), 0.into(), 612.into(), 792.into()]);
    page.set(
        "Annots",
        if indirect_annots {
            Object::Reference(doc.add_object(Object::Array(references)))
        } else {
            Object::Array(references)
        },
    );
    let page_id = doc.add_object(page);
    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Kids", vec![Object::Reference(page_id)]);
    pages.set("Count", Object::Integer(1));
    doc.objects.insert(pages_id, Object::Dictionary(pages));
    let mut catalog = Dictionary::new();
    catalog.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog.set("Pages", Object::Reference(pages_id));
    let catalog_id = doc.add_object(catalog);
    doc.trailer.set("Root", Object::Reference(catalog_id));
    doc.save(file.path()).unwrap();
    file
}

/// 一份用传统交叉引用表保存的 PDF（`xref` 表，不是流），第一页上有一条便签。
pub fn classic_xref_pdf() -> Vec<u8> {
    let annotations = parse(&annots_xml(
        r#"<text name="original" page="0" rect="10,10,30,30"><contents>original note</contents></text>"#,
    ));
    let source = export_new(&annotations);
    let mut document = lopdf::Document::load(source.path()).unwrap();
    document.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).unwrap();
    bytes
}

/// [`classic_xref_pdf`] 的变体：`xref` 关键字后面的换行换成 `separator`，文件末尾再加上 `suffix`。
/// 这是有的生成工具的不规范写法，库在 `read::reader` 里兼容它。
pub fn inline_xref_pdf(separator: u8, suffix: &[u8]) -> Vec<u8> {
    let mut bytes = classic_xref_pdf();
    let xref_start = lopdf::Document::load_mem(&bytes).unwrap().xref_start;
    assert_eq!(&bytes[xref_start..xref_start + 5], b"xref\n");
    bytes[xref_start + 4] = separator;
    bytes.extend_from_slice(suffix);
    bytes
}

// ---------- 查 PDF ----------

/// 第一页上的注释，按顺序返回它们的对象编号。
pub fn page_one_annotation_ids(pdf: &lopdf::Document) -> Vec<lopdf::ObjectId> {
    pdf.get_object(pdf.get_pages()[&1])
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|annotation| annotation.as_reference().unwrap())
        .collect()
}

/// 一条注释的正常外观，也就是 `/AP` 里 `/N` 指向的那个流。
pub fn appearance_stream<'a>(pdf: &'a lopdf::Document, dict: &Dictionary) -> &'a lopdf::Stream {
    let id = dict
        .get(b"AP")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"N")
        .unwrap()
        .as_reference()
        .unwrap();
    pdf.get_object(id).unwrap().as_stream().unwrap()
}

/// 流的内容。压缩过的先解压，解不开就返回原来的字节。
pub fn stream_bytes(stream: &lopdf::Stream) -> Vec<u8> {
    stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone())
}

/// 流里的绘图指令。
pub fn operations(stream: &lopdf::Stream) -> Vec<lopdf::content::Operation> {
    lopdf::content::Content::decode(&stream_bytes(stream))
        .unwrap()
        .operations
}

/// 外观流的内容当成文字，用来找里面有没有某一段指令。
pub fn appearance_content(pdf: &lopdf::Document, dict: &Dictionary) -> String {
    String::from_utf8_lossy(&stream_bytes(appearance_stream(pdf, dict))).into_owned()
}

/// 我们导出的注释里，`/NM` 等于 `name` 的那一条的字典。
pub fn exported_annotation<'a>(pdf: &'a lopdf::Document, name: &str) -> &'a Dictionary {
    pdf.objects
        .values()
        .filter_map(|object| object.as_dict().ok())
        .find(|dict| matches!(dict.get(b"NM"), Ok(Object::String(bytes, _)) if bytes == name.as_bytes()))
        .unwrap_or_else(|| panic!("没有名叫 {name:?} 的注释"))
}

/// 字典里一个字符串条目的原始字节。
pub fn text_of<'a>(dict: &'a Dictionary, key: &[u8]) -> &'a [u8] {
    match dict.get(key).unwrap() {
        Object::String(bytes, _) => bytes,
        other => panic!(
            "{:?} 不是一个字符串: {other:?}",
            String::from_utf8_lossy(key)
        ),
    }
}

/// 边框宽度，也就是 `/BS` 里的 `/W`。
pub fn border_width(dict: &Dictionary) -> f32 {
    dict.get(b"BS")
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"W")
        .unwrap()
        .as_float()
        .unwrap()
}

/// 外观流里，设置填充色之后跟着的第一个矩形，写成 `x y w h`。
pub fn first_fill_rect(content: &str) -> [f32; 4] {
    let start = content.find(" rg\n").map(|at| at + " rg\n".len()).unwrap();
    let end = start + content[start..].find(" re\n").unwrap();
    let mut values = content[start..end]
        .split(' ')
        .map(|value| value.parse::<f32>().unwrap());
    let mut rect = [0.0; 4];
    for slot in &mut rect {
        *slot = values.next().unwrap();
    }
    rect
}

/// 写出的 XFDF 里，名叫 `name` 的注释的开始标签。
pub fn start_tag<'a>(output: &'a str, name: &str) -> &'a str {
    let needle = format!("name=\"{name}\"");
    let at = output.find(&needle).unwrap();
    &output[at - "<freetext ".len()..output[at..].find('>').unwrap() + at + 1]
}
