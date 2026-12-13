//! 边框：线宽、样式、虚线，以及它们对外观的影响。
//!
//! 实线和虚线有外观。斜面、内凹、下划线三种只把样式写进字典，外观交给阅读器，并给出转换警告。

use super::*;

impl PdfAnnotationExporter {
    // 有线宽的注释类型（画线的那几类）的线宽；便签、标记、图章等没有线宽，返回 `None`。
    pub(in crate::pdf) fn border_width(annotation: &Annotation) -> Option<f32> {
        match annotation {
            Annotation::FreeText(a) => Some(a.width),
            Annotation::Square(a) => Some(a.width),
            Annotation::Circle(a) => Some(a.width),
            Annotation::Line(a) => Some(a.width),
            Annotation::Polygon(a) => Some(a.width),
            Annotation::Ink(a) => Some(a.width),
            Annotation::Link(a) => Some(a.border_width),
            _ => None,
        }
    }

    // 写 PDF 之前检查会写出非法 PDF 的数据：intent、线宽、虚线，以及 FreeText 的对齐、内边距、引出线。
    // 调用方自己构造的 [`Annotation`] 也走这里，所以不能假设解析器已经校验过。
    pub(in crate::pdf) fn validate_advanced_fields(annotation: &Annotation) -> Result<()> {
        let base = annotation.base();
        if base
            .intent
            .as_ref()
            .is_some_and(|i| i.is_empty() || i.chars().any(|c| c.is_whitespace() || c.is_control()))
        {
            return Err(processing("Intent 必须是非空名称，不含空白/控制字符"));
        }
        let width = Self::border_width(annotation);
        if width.is_some_and(|w| !w.is_finite() || w < 0.0) {
            return Err(processing("边框宽度必须是非负有限数"));
        }
        if width.is_none() && (base.border_style.is_some() || base.dashes.is_some()) {
            return Err(processing("当前注释类型不支持 BS 边框"));
        }
        if let Some(dashes) = &base.dashes {
            if dashes.iter().any(|n| !n.is_finite() || *n < 0.0)
                || (!dashes.is_empty() && !dashes.iter().any(|n| *n > 0.0))
            {
                return Err(processing("虚线长度必须非负有限，非空数组至少包含一个正数"));
            }
        }
        if let Annotation::FreeText(text) = annotation {
            if !(0..=2).contains(&text.align) {
                return Err(processing("FreeText align 必须是 0、1 或 2"));
            }
            if let Some(fringe) = &text.fringe {
                if [fringe.left, fringe.bottom, fringe.right, fringe.top]
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0.0 || !(*v as f32).is_finite())
                {
                    return Err(processing("FreeText fringe 必须是四个非负有限数"));
                }
            }
            if text
                .callout
                .as_ref()
                .is_some_and(|c| CalloutLine::from_coordinates(&c.coordinates()).is_none())
            {
                return Err(processing("FreeText callout 坐标必须是有限数"));
            }
        }
        Ok(())
    }

    // 实际生效的边框样式：没写样式时，有虚线参数就按虚线，否则按实线。
    pub(in crate::pdf) fn effective_border_style(base: &AnnotationBase) -> BorderStyle {
        base.border_style.unwrap_or_else(|| {
            if base.dashes.is_some() {
                BorderStyle::Dashed
            } else {
                BorderStyle::Solid
            }
        })
    }

    // 外观流开头的虚线设置。虚线边框用给定的参数（没给时是 `[3]`），其他样式写 `[] 0 d`，也就是实线。
    pub(in crate::pdf) fn border_dash_commands(base: &AnnotationBase) -> String {
        let dashes = if Self::effective_border_style(base) == BorderStyle::Dashed {
            base.dashes.as_deref().unwrap_or(&[3.0])
        } else {
            &[]
        };
        format!(
            "[{}] 0 d\n",
            dashes
                .iter()
                .map(f32::to_string)
                .collect::<Vec<_>>()
                .join(" ")
        )
    }

    // 把线宽、样式、虚线参数写进 PDF 的 `/BS` 字典。
    //
    // bevelled / inset / underline 这三种样式库画不出对应的外观，所以去掉已有的 `/AP` 交给阅读器自己画：
    // 留着一份实线外观会和 `/BS` 里的样式对不上。
    pub(in crate::pdf) fn apply_border_fields(
        dict: &mut lopdf::Dictionary,
        base: &AnnotationBase,
        width: f32,
    ) {
        let style = Self::effective_border_style(base);
        let mut border = lopdf::Dictionary::new();
        border.set("W", number(width));
        border.set(
            "S",
            lopdf::Object::Name(style.pdf_name().as_bytes().to_vec()),
        );
        if let Some(dashes) = &base.dashes {
            border.set(
                "D",
                lopdf::Object::Array(dashes.iter().map(|n| number(*n)).collect()),
            );
        }
        dict.set("BS", border);
        if matches!(
            style,
            BorderStyle::Bevelled | BorderStyle::Inset | BorderStyle::Underline
        ) {
            dict.remove(b"AP");
        }
    }

    // 给已经生成的外观流套一层 `q … Q`，在最前面设置透明度（图形状态 `/BorderOpacity`，
    // 描边和填充都取注释的 opacity）和虚线。图形状态登记在这份外观流自己的 `/Resources` 里，
    // 不会影响页面上的其他内容。
    pub(in crate::pdf) fn apply_shape_appearance_properties(
        document: &mut lopdf::Document,
        dict: &lopdf::Dictionary,
        base: &AnnotationBase,
    ) -> Result<()> {
        let Ok(appearance) = dict.get(b"AP") else {
            return Ok(());
        };
        let id = appearance.as_dict()?.get(b"N")?.as_reference()?;
        let stream = document.get_object_mut(id)?.as_stream_mut()?;
        let mut content =
            format!("q\n/BorderOpacity gs\n{}", Self::border_dash_commands(base)).into_bytes();
        content.extend_from_slice(&stream.content);
        content.extend_from_slice(b"\nQ\n");
        stream.set_content(content);
        let mut state = lopdf::Dictionary::new();
        state.set("Type", lopdf::Object::Name(b"ExtGState".to_vec()));
        state.set("CA", number(base.opacity));
        state.set("ca", number(base.opacity));
        let mut states = lopdf::Dictionary::new();
        states.set("BorderOpacity", state);
        let resources = stream.dict.get_mut(b"Resources")?.as_dict_mut()?;
        resources.set("ExtGState", states);
        Ok(())
    }
}
