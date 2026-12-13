//! 从 PDF 里读边框：线宽、样式、虚线。线宽依次看 `/BS` 的 `/W`、`/Border` 数组。

use super::*;

impl PdfAnnotationExporter {
    // 从 PDF 读边框样式和虚线参数。优先读 `/BS` 字典；没有时退回旧的 `/Border` 数组
    //（`[横偏移 竖偏移 线宽 [虚线…]]`，有第 4 个元素就算虚线）。
    pub(in crate::pdf) fn read_border_fields(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<(Option<BorderStyle>, Option<Vec<f32>>)> {
        let (style, values) = if let Ok(bs) = dict.get(b"BS") {
            let bs = Self::resolve_object(document, bs)?.as_dict()?;
            // WebViewer 写虚线边框时样式名是空的（/BS << /S / /D [4 2] >>）：有虚线参数就是虚线，否则实线。
            let name = Self::dict_name_or_string(document, bs, b"S")?.unwrap_or_else(|| "S".into());
            let style = if name.is_empty() {
                let style = if bs.has(b"D") {
                    BorderStyle::Dashed
                } else {
                    BorderStyle::Solid
                };
                warn!("PDF BS/S 为空，按 {:?} 处理", style);
                style
            } else {
                BorderStyle::from_name(&name)
                    .ok_or_else(|| processing(format!("不支持的 PDF BS/S: {name}")))?
            };
            (Some(style), Self::dict_number_list(document, bs, b"D")?)
        } else if let Ok(border) = dict.get(b"Border") {
            let border = Self::resolve_object(document, border)?.as_array()?;
            let values = match border.get(3) {
                Some(value) => Some(
                    Self::resolve_object(document, value)?
                        .as_array()?
                        .iter()
                        .map(|v| {
                            Self::object_number(Self::resolve_object(document, v)?)
                                .ok_or_else(|| processing("Border 虚线参数不是数字"))
                        })
                        .collect::<Result<Vec<_>>>()?,
                ),
                None => None,
            };
            (
                Some(if values.is_some() {
                    BorderStyle::Dashed
                } else {
                    BorderStyle::Solid
                }),
                values,
            )
        } else {
            (None, None)
        };
        let dashes = values
            .map(|values| {
                if values
                    .iter()
                    .any(|n| !n.is_finite() || *n < 0.0 || !(*n as f32).is_finite())
                    || (!values.is_empty() && !values.iter().any(|n| *n > 0.0))
                {
                    return Err(processing("无效 PDF 虚线数组"));
                }
                Ok(values.iter().map(|n| *n as f32).collect())
            })
            .transpose()?;
        Ok((style, dashes))
    }
}
