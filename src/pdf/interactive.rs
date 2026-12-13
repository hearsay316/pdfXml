//! 链接（Link）的读写和插入符（Caret）的外观。
//!
//! 链接的动作在这里只被当成数据读取和写出：库不识别 JavaScript、Launch、远程一类的动作，也从不执行任何动作。
use super::*;

impl PdfAnnotationExporter {
    // 把 Link 的目标写进 PDF 字典。只写 URI 动作、命名目的地和页内跳转三种。
    //
    // 页内跳转的目的地数组第一个元素是对页面的引用，但写这里时页面还没有编号，
    // 所以先放一个空引用占位，由 resolve_pending_link_destinations 在页面树建完之后回填。
    pub(super) fn build_link_fields(
        dict: &mut lopdf::Dictionary,
        link: &LinkAnnotation,
    ) -> Result<()> {
        if !link.border_width.is_finite() || link.border_width < 0.0 {
            return Err(processing("Link border_width 必须是非负有限数"));
        }
        dict.set(
            "H",
            lopdf::Object::Name(link.highlight_mode.pdf_name().as_bytes().to_vec()),
        );
        dict.set(
            "Border",
            lopdf::Object::Array(vec![0.into(), 0.into(), number(link.border_width)]),
        );
        if let Some(coords) = &link.coords {
            let points =
                Self::parse_quadpoints(coords).ok_or_else(|| processing("无效 Link QuadPoints"))?;
            dict.set("QuadPoints", points);
        }
        match &link.target {
            Some(LinkTarget::Uri { uri, is_map }) => {
                let mut action = lopdf::Dictionary::new();
                action.set("S", lopdf::Object::Name(b"URI".to_vec()));
                action.set("URI", lopdf::Object::string_literal(uri.clone()));
                action.set("IsMap", lopdf::Object::Boolean(*is_map));
                dict.set("A", action);
            }
            Some(LinkTarget::Named { name }) => {
                dict.set("Dest", pdf_text_string(name));
            }
            Some(LinkTarget::Page { view, .. }) => {
                crate::xfdf::validate_link_view(view)?;
                // 第一个元素先放空引用，页面建完后回填（见 resolve_pending_link_destinations）。
                let mut destination = vec![
                    lopdf::Object::Null,
                    lopdf::Object::Name(view.mode.name().as_bytes().to_vec()),
                ];
                destination.extend(view.parameters.iter().map(|parameter| match parameter {
                    Some(value) => number(*value),
                    None => lopdf::Object::Null,
                }));
                dict.set("Dest", lopdf::Object::Array(destination));
            }
            None => {}
        }
        Ok(())
    }

    // 页面树建好之后，把 build_link_fields 留下的空引用换成真正的页面对象。
    //
    // 目标页在结果里不存在时直接报错，整个导出失败（发生在写文件之前），
    // 不写出指向不存在页面的链接。
    pub(super) fn resolve_pending_link_destinations(
        &mut self,
        document: &mut lopdf::Document,
    ) -> Result<()> {
        let pages = document.get_pages();
        for (annotation_id, target_page) in self.pending_link_destinations.drain(..) {
            let page_number = u32::try_from(target_page)
                .ok()
                .and_then(|p| p.checked_add(1))
                .ok_or_else(|| processing("Link 目标页码超出 PDF 范围"))?;
            let page_id = *pages.get(&page_number).ok_or_else(|| {
                processing(format!(
                    "Link 目标页 {} 不存在（零基页码）；不会写入失效的页面引用",
                    target_page
                ))
            })?;
            let dict = document.get_object_mut(annotation_id)?.as_dict_mut()?;
            let destination = dict.get_mut(b"Dest")?.as_array_mut()?;
            destination[0] = lopdf::Object::Reference(page_id);
        }
        Ok(())
    }

    // 插入符的外观流。默认画一个由左右底角连到顶边中点的 ∧ 形；
    // `symbol="P"` 时改成一个 ¶ 字符（WinAnsi 编码的 0xB6，八进制写法 `\266`）。
    // 内边距（fringe）之内放不下标记时不生成外观，交给阅读器自己画。
    pub(super) fn build_caret_appearance(caret: &CaretAnnotation) -> Option<lopdf::Object> {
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
