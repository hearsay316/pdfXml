//! 中文的外观。阅读器重新画外观时用的是不嵌入的字体，所以这里照着一份系统中文字体，
//! 把每个字的轮廓直接画进外观流，不依赖阅读器有没有字体。

use super::shapes::background_commands;
use super::text::normalize_ap_text;
use super::*;

// 这个结构体是给 ttf-parser 用的“画笔”。
// 字体库告诉我们：一个字形要 move_to / line_to / curve_to 到哪里，
// 我们就在这里把这些动作翻译成 PDF path 命令。
pub(in crate::pdf) struct GlyphPathBuilder {
    pub(in crate::pdf) path: String,
    pub(in crate::pdf) current_x: f32,
    pub(in crate::pdf) current_y: f32,
    pub(in crate::pdf) start_x: f32,
    pub(in crate::pdf) start_y: f32,
    pub(in crate::pdf) has_current_point: bool,
}

// ttf-parser 回调字形轮廓时用的“画笔”：直线写成 `l`，三次曲线写成 `c`。
// 二次曲线（TrueType 字形用它）PDF 里没有对应命令，按标准的 2/3 公式换算成三次曲线。
// 记住当前点和起点，是因为换算二次曲线要用当前点，闭合路径（`h`）后当前点要回到起点。
impl OutlineBuilder for GlyphPathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.push_str(&format!("{} {} m\n", x, y));
        self.current_x = x;
        self.current_y = y;
        self.start_x = x;
        self.start_y = y;
        self.has_current_point = true;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.push_str(&format!("{} {} l\n", x, y));
        self.current_x = x;
        self.current_y = y;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if !self.has_current_point {
            self.move_to(x, y);
            return;
        }

        let x0 = self.current_x;
        let y0 = self.current_y;
        let c1x = x0 + (2.0 / 3.0) * (x1 - x0);
        let c1y = y0 + (2.0 / 3.0) * (y1 - y0);
        let c2x = x + (2.0 / 3.0) * (x1 - x);
        let c2y = y + (2.0 / 3.0) * (y1 - y);
        self.path
            .push_str(&format!("{} {} {} {} {} {} c\n", c1x, c1y, c2x, c2y, x, y));
        self.current_x = x;
        self.current_y = y;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path
            .push_str(&format!("{} {} {} {} {} {} c\n", x1, y1, x2, y2, x, y));
        self.current_x = x;
        self.current_y = y;
    }

    fn close(&mut self) {
        self.path.push_str("h\n");
        self.current_x = self.start_x;
        self.current_y = self.start_y;
    }
}

impl PdfAnnotationExporter {
    pub(in crate::pdf) fn build_cjk_ap_stream(
        spec: &FreeTextRenderSpec,
        rect: Option<&Rect>,
    ) -> Result<lopdf::Object> {
        // 标准 14 款字体里没有中文字形，所以不走“用字体写字”那条路，
        // 而是取出系统中文字体的字形轮廓，把每个字当成路径填出来。阅读器不需要装这款字体。
        let (font_path, font_bytes) = Self::load_chinese_font_bytes()?;
        let face = Self::parse_chinese_face(&font_path, &font_bytes)?;
        let font_size = parse_font_size_from_da(&spec.da);
        let (width, height) = if let Some(rect) = rect {
            (
                ((rect.right - rect.left).abs() as f32).max(1.0),
                ((rect.top - rect.bottom).abs() as f32).max(font_size + 4.0),
            )
        } else {
            (100.0, (font_size + 4.0).max(20.0))
        };

        let (r, g, b) = extract_fill_color_from_da(&spec.da);
        let units_per_em = face.units_per_em() as f32;
        let scale = font_size / units_per_em;
        // 多行文本：每行单独排版，行与行之间按字号推进。
        let line_height = font_size * 1.2;
        let top_baseline = (height - font_size).max(2.0) + font_size * 0.15;
        let max_lines = (((top_baseline - 2.0) / line_height).floor() as usize).max(1);

        // 有底色时先把整块画布涂成背景色，再填字形。
        let background = background_commands(spec.background, width, height);
        let mut content = format!("q\n{background}{} {} {} rg\n", r, g, b);
        let rendered = normalize_ap_text(&spec.contents);
        for (line_index, line) in rendered.lines().take(max_lines).enumerate() {
            let baseline = (top_baseline - line_index as f32 * line_height).max(2.0);
            let advances: Vec<f32> = line
                .chars()
                .map(|ch| {
                    face.glyph_index(ch)
                        .and_then(|gid| face.glyph_hor_advance(gid))
                        .map(|w| w as f32 * scale)
                        .unwrap_or(font_size)
                })
                .collect();
            let total_advance: f32 = advances.iter().sum();
            let mut x_cursor = if spec.align == 1 {
                ((width - total_advance) / 2.0).max(2.0)
            } else if spec.align == 2 {
                (width - total_advance - 2.0).max(2.0)
            } else {
                2.0
            };

            for (index, ch) in line.chars().enumerate() {
                if let Some(glyph_id) = face.glyph_index(ch) {
                    let mut builder = GlyphPathBuilder::new();
                    if face.outline_glyph(glyph_id, &mut builder).is_some() {
                        // 对每个字符：
                        // 1. 取字形轮廓
                        // 2. 缩放到目标字号
                        // 3. 平移到当前 x_cursor 位置
                        // 4. 用 path 填充出来
                        content.push_str("q\n");
                        content.push_str(&format!(
                            "{} 0 0 {} {} {} cm\n",
                            scale, scale, x_cursor, baseline
                        ));
                        content.push_str(&builder.path);
                        content.push_str("f\nQ\n");
                    }
                }
                x_cursor += advances[index].max(font_size * 0.5);
            }
        }
        content.push_str("Q\n");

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

        Ok(lopdf::Object::Stream(lopdf::Stream::new(
            stream_dict,
            content.into_bytes(),
        )))
    }
}

impl GlyphPathBuilder {
    fn new() -> Self {
        Self {
            path: String::new(),
            current_x: 0.0,
            current_y: 0.0,
            start_x: 0.0,
            start_y: 0.0,
            has_current_point: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quadratic_curve_conversion_uses_current_point() {
        let mut builder = GlyphPathBuilder::new();
        builder.move_to(10.0, 20.0);
        builder.quad_to(16.0, 26.0, 30.0, 40.0);
        assert!(builder.path.contains("14 24 20.666666 30.666666 30 40 c"));
    }
}
