//! 自由文本的外观：底色、边框、文字。文字用 `defaultappearance` 里的字体和字号画，
//! 换行按内容里的换行符来，不自动折行。

use super::shapes::background_commands;
use super::*;

// 转义 PDF 字面量字符串里的反斜杠和圆括号。
pub(in crate::pdf) fn escape_pdf_literal_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// 渲染前整理文本：统一换行符，并把制表符展开成空格。
///
/// 注释正文可能来自不同工具，换行既可能是 `\n`、`\r\n` 或单独的 `\r`，
/// 制表符在 PDF 文本里没有意义，展开成空格才能正常显示。
pub(in crate::pdf) fn normalize_ap_text(contents: &str) -> String {
    contents
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
}

#[derive(Debug, Clone)]
pub(in crate::pdf) struct FreeTextRenderSpec {
    // 真正要画出来的文字内容。
    pub(in crate::pdf) contents: String,
    // PDF 里的默认外观字符串（DA）。
    // 里面通常带字体、字号、颜色这类信息。
    pub(in crate::pdf) da: String,
    // 对齐方式：0=左对齐，1=居中，2=右对齐。
    pub(in crate::pdf) align: i32,
    // 是否包含中文/中日韩文字。
    // 这个标记会决定后面走“普通文字 AP”还是“字形轮廓 AP”。
    pub(in crate::pdf) is_cjk: bool,
    // 文本框的背景色，也就是 XFDF 的 `color`（PDF 的 `/C`）。`None` 表示没有底色。
    // WebViewer 导入 XFDF 时把它铺满文本框，再在上面画边框和文字，这里照做。
    pub(in crate::pdf) background: Option<(f32, f32, f32)>,
}

impl PdfAnnotationExporter {
    /// 只有一层底色、没有文字的外观流，给正文为空的 FreeText 用：它仍然是一块有底色的框。
    pub(in crate::pdf) fn build_background_ap_stream(
        rect: Option<&Rect>,
        background: (f32, f32, f32),
    ) -> lopdf::Object {
        // 画布和带文字的外观流一样大，都是注释矩形的宽高。
        let (width, height) = match rect {
            Some(rect) => (
                ((rect.right - rect.left).abs() as f32).max(1.0),
                ((rect.top - rect.bottom).abs() as f32).max(16.0),
            ),
            None => (100.0, 20.0),
        };
        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    number(0.0),
                    number(0.0),
                    number(width),
                    number(height),
                ]),
            ),
        ]);
        let fill = background_commands(Some(background), width, height);
        let content = format!("q\n{fill}Q\n");
        lopdf::Object::Stream(lopdf::Stream::new(stream_dict, content.into_bytes()))
    }

    // AP 可以理解成“这条注释真正画出来长什么样”。
    // 对普通西文文字来说，这里做的事情就是：
    // 1. 算出一个框
    // 2. 选字体和颜色
    // 3. 把文字画进这个框里
    pub(in crate::pdf) fn build_text_ap_stream(
        spec: &FreeTextRenderSpec,
        rect: Option<&Rect>,
    ) -> lopdf::Object {
        // 字体取默认外观串里写的那个；字号没有或无效时按 12 算。
        let font_size = parse_font_size_from_da(&spec.da);
        // 外观流里的字体资源名必须和 `/DA` 里的一致：阅读器显示 FreeText 时优先看外观流，
        // 两边字体不一样，显示出来的字就会和再次编辑时不一样。
        let font_resource =
            parse_font_resource_name_from_da(&spec.da).unwrap_or_else(|| "Helvetica".to_string());
        let base_font = normalize_base_font_name(&font_resource);
        let (width, height) = if let Some(rect) = rect {
            (
                ((rect.right - rect.left).abs() as f32).max(1.0),
                ((rect.top - rect.bottom).abs() as f32).max(font_size + 4.0),
            )
        } else {
            (100.0, (font_size + 4.0).max(20.0))
        };

        let (r, g, b) = extract_fill_color_from_da(&spec.da);
        // 注释内容可能包含多行文本。PDF 的一个 Tj 只画一行，
        // 所以这里按行拆分，每行单独设置文本矩阵，避免多行叠在一起。
        let line_height = font_size * 1.2;
        let top_baseline = (height - font_size).max(2.0);
        let max_lines = (((top_baseline - 2.0) / line_height).floor() as usize).max(1);
        let mut text_ops = String::new();
        let rendered = normalize_ap_text(&spec.contents);
        for (index, line) in rendered.lines().take(max_lines).enumerate() {
            // 这里的 text_width 只是一个近似值，目的不是排版系统级精确，
            // 而是让左中右对齐大致可用。
            let line_width = line.chars().count() as f32 * font_size * 0.55;
            let x = if spec.align == 1 {
                ((width - line_width) / 2.0).max(2.0)
            } else if spec.align == 2 {
                (width - line_width - 2.0).max(2.0)
            } else {
                2.0
            };
            let baseline = (top_baseline - index as f32 * line_height).max(2.0);
            text_ops.push_str(&format!(
                "1 0 0 1 {} {} Tm\n({}) Tj\n",
                x,
                baseline,
                escape_pdf_literal_string(line)
            ));
        }

        // 有底色时先把整块画布涂成背景色，再在上面画文字。
        let background = background_commands(spec.background, width, height);
        let content = format!(
            "q\n{background}{} {} {} rg\nBT\n/{} {} Tf\n{}ET\nQ\n",
            r, g, b, font_resource, font_size, text_ops
        );

        let mut helv = lopdf::Dictionary::new();
        helv.set("Type", lopdf::Object::Name(b"Font".to_vec()));
        helv.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
        helv.set("BaseFont", lopdf::Object::Name(base_font.into_bytes()));

        let stream_dict = lopdf::Dictionary::from_iter(vec![
            ("Type", lopdf::Object::Name(b"XObject".to_vec())),
            ("Subtype", lopdf::Object::Name(b"Form".to_vec())),
            (
                "BBox",
                lopdf::Object::Array(vec![
                    number(0.0),
                    number(0.0),
                    number(width),
                    number(height),
                ]),
            ),
            (
                "Resources",
                lopdf::Object::Dictionary({
                    let mut resources = lopdf::Dictionary::new();
                    resources.set(
                        "Font",
                        lopdf::Object::Dictionary({
                            let mut fonts = lopdf::Dictionary::new();
                            fonts.set(font_resource.as_bytes(), lopdf::Object::Dictionary(helv));
                            fonts
                        }),
                    );
                    resources
                }),
            ),
        ]);

        lopdf::Object::Stream(lopdf::Stream::new(stream_dict, content.into_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_escape_pdf_literal_string() {
        assert_eq!(escape_pdf_literal_string("(a)\\b"), "\\(a\\)\\\\b");
    }
}
