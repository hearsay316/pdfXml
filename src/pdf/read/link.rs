//! 从 PDF 里读链接。动作只是数据：只认网页地址、页内跳转、命名目的地三种。
//! JavaScript、Launch、跳到别的 PDF 这类动作不识别，也从不执行。

use super::*;

impl PdfAnnotationExporter {
    // 从 PDF 字典读一条 Link。`/A` 和 `/Dest` 同时存在时不猜该用哪个，直接报错，
    // 这条注释会被跳过并记进 skipped。动作只认 URI 和 GoTo，JavaScript、Launch 等一律不转成数据。
    pub(in crate::pdf) fn read_link(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        base: AnnotationBase,
    ) -> Result<LinkAnnotation> {
        if dict.has(b"A") && dict.has(b"Dest") {
            return Err(processing("Link 同时包含 A 与 Dest，拒绝猜测目标"));
        }
        let target = if let Ok(destination) = dict.get(b"Dest") {
            Some(Self::read_link_destination(document, destination)?)
        } else if let Ok(action) = dict.get(b"A") {
            let action = Self::resolve_object(document, action)?.as_dict()?;
            match Self::dict_name_or_string(document, action, b"S")?.as_deref() {
                Some("URI") => Some(LinkTarget::Uri {
                    uri: Self::dict_string(document, action, b"URI")?
                        .ok_or_else(|| processing("URI 动作缺少 URI"))?,
                    is_map: Self::dict_bool(document, action, b"IsMap")?.unwrap_or(false),
                }),
                Some("GoTo") => Some(Self::read_link_destination(document, action.get(b"D")?)?),
                other => {
                    return Err(processing(format!(
                        "暂不支持 Link 动作 {other:?}，不执行 JavaScript/Launch/远程动作"
                    )))
                }
            }
        } else {
            None
        };
        let highlight_mode = match Self::dict_name_or_string(document, dict, b"H")?
            .as_deref()
            .unwrap_or("I")
        {
            "N" => LinkHighlightMode::None,
            "I" => LinkHighlightMode::Invert,
            "O" => LinkHighlightMode::Outline,
            "P" => LinkHighlightMode::Push,
            other => return Err(processing(format!("未知 Link /H: {other}"))),
        };
        let border_width = Self::annotation_width(document, dict)?.unwrap_or(0.0);
        if !border_width.is_finite() || border_width < 0.0 {
            return Err(processing("无效 Link 边框宽度"));
        }
        Ok(LinkAnnotation {
            base,
            target,
            highlight_mode,
            border_width,
            coords: Self::dict_number_list(document, dict, b"QuadPoints")?
                .map(Self::numbers_to_csv),
        })
    }

    // 读链接目的地。字符串或名称是命名目的地；数组是 `[页面引用 模式 参数…]`，
    // 其中的页码就是这个页面在页面树里的序号（从 0 起）。
    pub(in crate::pdf) fn read_link_destination(
        document: &lopdf::Document,
        object: &lopdf::Object,
    ) -> Result<LinkTarget> {
        let destination = Self::resolve_object(document, object)?;
        if matches!(
            destination,
            lopdf::Object::String(..) | lopdf::Object::Name(..)
        ) {
            return Ok(LinkTarget::Named {
                name: Self::object_string(destination)
                    .ok_or_else(|| processing("命名目的地解码失败"))?,
            });
        }
        let values = destination.as_array()?;
        if values.len() < 2 {
            return Err(processing("Link 目的地数组不完整"));
        }
        let page_id = document
            .dereference(&values[0])?
            .0
            .ok_or_else(|| processing("内部 Link 目的地必须引用页面对象"))?;
        let page = document
            .get_pages()
            .into_iter()
            .find_map(|(number, id)| (id == page_id).then_some((number - 1) as usize))
            .ok_or_else(|| processing("Link 目的地不在页面树中"))?;
        let mode = Self::object_name(Self::resolve_object(document, &values[1])?)
            .and_then(|name| LinkDestinationMode::from_name(&name))
            .ok_or_else(|| processing("不支持的 Link 目的地模式"))?;
        if values.len() != 2 + mode.parameter_names().len() {
            return Err(processing("Link 目的地参数数量不正确"));
        }
        let mut parameters = Vec::new();
        for value in &values[2..] {
            let value = Self::resolve_object(document, value)?;
            let parameter = match value {
                lopdf::Object::Null => None,
                other => Some(
                    Self::object_number(other)
                        .ok_or_else(|| processing("Link 目的地参数不是数字/null"))?,
                ),
            };
            parameters.push(parameter);
        }
        let view = LinkDestinationView { mode, parameters };
        crate::xfdf::validate_link_view(&view)?;
        Ok(LinkTarget::Page { page, view })
    }
}
