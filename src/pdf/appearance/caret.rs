//! 插入符的外观。默认画一个 ∧ 形，`symbol="P"` 时画一个段落标记 ¶。

use super::*;

impl PdfAnnotationExporter {
    // 插入符的外观流。默认画一个由左右底角连到顶边中点的 ∧ 形；
    // `symbol="P"` 时改成一个 ¶ 字符（WinAnsi 编码的 0xB6，八进制写法 `\266`）。
    // 内边距（fringe）之内放不下标记时不生成外观，交给阅读器自己画。
    pub(in crate::pdf) fn build_caret_appearance(caret: &CaretAnnotation) -> Option<lopdf::Object> {
        let rect = caret.base.rect.as_ref()?;
        let fringe = caret.fringe.clone().unwrap_or(Rect {
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
            top: 0.0,
        });
        let width = (rect.right - rect.left) as f32;
        let height = (rect.top - rect.bottom) as f32;
        let mark_width = width - fringe.left as f32 - fringe.right as f32;
        let mark_height = height - fringe.bottom as f32 - fringe.top as f32;
        if !width.is_finite() || !height.is_finite() || mark_width <= 0.0 || mark_height <= 0.0 {
            return None;
        }
        let color = caret
            .base
            .color
            .as_deref()
            .and_then(Color::from_hex)
            .unwrap_or_default();
        let x = fringe.left as f32;
        let y = fringe.bottom as f32;
        let mut resources = lopdf::Dictionary::new();
        let drawing = if caret.symbol == CaretSymbol::P {
            let mut font = lopdf::Dictionary::new();
            font.set("Type", lopdf::Object::Name(b"Font".to_vec()));
            font.set("Subtype", lopdf::Object::Name(b"Type1".to_vec()));
            font.set("BaseFont", lopdf::Object::Name(b"Helvetica".to_vec()));
            font.set("Encoding", lopdf::Object::Name(b"WinAnsiEncoding".to_vec()));
            let mut fonts = lopdf::Dictionary::new();
            fonts.set("F1", font);
            resources.set("Font", fonts);
            let size = mark_height.min(mark_width / 0.6);
            format!("BT /F1 {size} Tf {x} {y} Td (\\266) Tj ET\n")
        } else {
            format!(
                "1 w {x} {y} m {} {} l {} {y} l S\n",
                x + mark_width / 2.0,
                y + mark_height,
                x + mark_width
            )
        };
        let mut gs = lopdf::Dictionary::new();
        gs.set("CA", number(caret.base.opacity));
        gs.set("ca", number(caret.base.opacity));
        let mut states = lopdf::Dictionary::new();
        states.set("GS1", gs);
        resources.set("ExtGState", states);
        let mut dict = lopdf::Dictionary::new();
        dict.set("Type", lopdf::Object::Name(b"XObject".to_vec()));
        dict.set("Subtype", lopdf::Object::Name(b"Form".to_vec()));
        dict.set(
            "BBox",
            lopdf::Object::Array(vec![
                number(0.0),
                number(0.0),
                number(width),
                number(height),
            ]),
        );
        dict.set("Resources", resources);
        let content = format!(
            "q /GS1 gs {} {} {} RG {} {} {} rg\n{drawing}Q\n",
            color.r, color.g, color.b, color.r, color.g, color.b
        );
        Some(lopdf::Object::Stream(lopdf::Stream::new(
            dict,
            content.into_bytes(),
        )))
    }
}
