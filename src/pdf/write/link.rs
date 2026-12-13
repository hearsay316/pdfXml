//! 把链接的目标写进 PDF 的注释字典。只写三种：网页地址、页内跳转、命名目的地。
//!
//! 页内跳转要引用页面对象，可是写这一条注释时页面还没有编号。先放一个空引用占位，
//! 等页面树建好以后，由 `resolve_pending_link_destinations` 回填。目标页不存在就报错，不写出点了没反应的链接。

use super::*;

impl PdfAnnotationExporter {
    // 把 Link 的目标写进 PDF 字典。只写 URI 动作、命名目的地和页内跳转三种。
    //
    // 页内跳转的目的地数组第一个元素是对页面的引用，但写这里时页面还没有编号，
    // 所以先放一个空引用占位，由 resolve_pending_link_destinations 在页面树建完之后回填。
    pub(in crate::pdf) fn build_link_fields(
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
    pub(in crate::pdf) fn resolve_pending_link_destinations(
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
}
