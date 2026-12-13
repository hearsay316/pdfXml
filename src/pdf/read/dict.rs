//! 读字典的小工具：按名字取值，顺着引用找到对象。取不到或者类型不对时返回 `None` 或者空。

use super::*;

impl PdfAnnotationExporter {
    // 取到引用指向的对象；本来就不是引用就原样返回。
    pub(in crate::pdf) fn resolve_object<'a>(
        document: &'a lopdf::Document,
        object: &'a lopdf::Object,
    ) -> Result<&'a lopdf::Object> {
        match object {
            lopdf::Object::Reference(id) => document
                .get_object(*id)
                .map_err(|e| PdfXmlError::PdfProcessing(format!("读取引用对象失败: {}", e))),
            other => Ok(other),
        }
    }

    // 对象是 PDF 名称（`/Highlight` 这种）时取出名字，去掉开头的斜杠。
    pub(in crate::pdf) fn object_name(object: &lopdf::Object) -> Option<String> {
        match object {
            lopdf::Object::Name(name) => Some(String::from_utf8_lossy(name).to_string()),
            _ => None,
        }
    }

    // 对象是字符串时解码成文本：带 BOM 的按 UTF-16BE，否则按 decode_pdf_text_bytes 的规则。名称也算字符串。
    pub(in crate::pdf) fn object_string(object: &lopdf::Object) -> Option<String> {
        match object {
            lopdf::Object::String(bytes, _) => {
                if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF && bytes.len() % 2 == 0
                {
                    let utf16: Vec<u16> = bytes[2..]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|pair| u16::from_be_bytes(*pair))
                        .collect();
                    String::from_utf16(&utf16).ok()
                } else {
                    Some(decode_pdf_text_bytes(bytes))
                }
            }
            lopdf::Object::Name(name) => Some(String::from_utf8_lossy(name).to_string()),
            _ => None,
        }
    }

    // 对象是整数或实数时取出数值。
    pub(in crate::pdf) fn object_number(object: &lopdf::Object) -> Option<f64> {
        match object {
            lopdf::Object::Integer(v) => Some(*v as f64),
            lopdf::Object::Real(v) => Some(*v),
            _ => None,
        }
    }

    // 读一个文本字段。字段不存在时返回 `Ok(None)`；类型不对时同样是 `None`，不报错。
    pub(in crate::pdf) fn dict_string(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<String>> {
        match dict.get(key) {
            Ok(obj) => Ok(Self::object_string(Self::resolve_object(document, obj)?)),
            Err(_) => Ok(None),
        }
    }

    // 读一个“名称或字符串”的字段：先按名称读，不是名称再按字符串读。
    pub(in crate::pdf) fn dict_name_or_string(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<String>> {
        match dict.get(key) {
            Ok(obj) => {
                let resolved = Self::resolve_object(document, obj)?;
                Ok(Self::object_name(resolved).or_else(|| Self::object_string(resolved)))
            }
            Err(_) => Ok(None),
        }
    }

    // 读一个整数字段（实数会被截断成整数）。
    pub(in crate::pdf) fn dict_integer(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<i64>> {
        match dict.get(key) {
            Ok(obj) => {
                Ok(Self::object_number(Self::resolve_object(document, obj)?).map(|v| v as i64))
            }
            Err(_) => Ok(None),
        }
    }

    // 读一个数字字段。
    pub(in crate::pdf) fn dict_number(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<f64>> {
        match dict.get(key) {
            Ok(obj) => Ok(Self::object_number(Self::resolve_object(document, obj)?)),
            Err(_) => Ok(None),
        }
    }

    // 读一个布尔值字段。
    pub(in crate::pdf) fn dict_bool(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<bool>> {
        match dict.get(key) {
            Ok(obj) => match Self::resolve_object(document, obj)? {
                lopdf::Object::Boolean(v) => Ok(Some(*v)),
                _ => Ok(None),
            },
            Err(_) => Ok(None),
        }
    }

    // 读一个数字数组字段。字段不存在时是 `None`；不是数组、或者里面有非数字和非有限数时返回错误，
    // 这条注释会被跳过。
    pub(in crate::pdf) fn dict_number_list(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<Vec<f64>>> {
        match dict.get(key) {
            Ok(obj) => {
                let arr = Self::resolve_object(document, obj)?
                    .as_array()
                    .map_err(|e| {
                        PdfXmlError::PdfProcessing(format!(
                            "字段 {:?} 不是数组: {}",
                            String::from_utf8_lossy(key),
                            e
                        ))
                    })?;
                let values = arr
                    .iter()
                    .map(|value| {
                        Self::object_number(Self::resolve_object(document, value)?)
                            .filter(|n| n.is_finite())
                            .ok_or_else(|| {
                                PdfXmlError::PdfProcessing(format!(
                                    "字段 {:?} 包含非数字/非有限数",
                                    String::from_utf8_lossy(key)
                                ))
                            })
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(Some(values))
            }
            Err(_) => Ok(None),
        }
    }

    // 读 `[左 下 右 上]` 形式的矩形。不足 4 个数时当作没有。
    pub(in crate::pdf) fn dict_rect(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<Rect>> {
        let Some(values) = Self::dict_number_list(document, dict, key)? else {
            return Ok(None);
        };
        if values.len() < 4 {
            return Ok(None);
        }
        Ok(Some(Rect {
            left: values[0],
            bottom: values[1],
            right: values[2],
            top: values[3],
        }))
    }

    // 读 `[r g b]` 形式的颜色，写成 `#RRGGBB`。不足 3 个数时当作没有，所以灰度写法（1 个分量）读不出来；
    // 只取前三个分量，所以 CMYK 写法（4 个分量）读出来的颜色是不对的。
    pub(in crate::pdf) fn dict_color(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<String>> {
        let Some(values) = Self::dict_number_list(document, dict, key)? else {
            return Ok(None);
        };
        if values.len() < 3 {
            return Ok(None);
        }
        Ok(Some(format!(
            "#{:02X}{:02X}{:02X}",
            (values[0].clamp(0.0, 1.0) * 255.0).round() as u8,
            (values[1].clamp(0.0, 1.0) * 255.0).round() as u8,
            (values[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        )))
    }

    // 读墨迹注释的 `/InkList`：外层数组的每一项是一笔，写成 XFDF 里的 `x,y;x,y`。
    pub(in crate::pdf) fn dict_ink_list(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        key: &[u8],
    ) -> Result<Option<Vec<String>>> {
        match dict.get(key) {
            Ok(obj) => {
                let outer = Self::resolve_object(document, obj)?
                    .as_array()
                    .map_err(|e| PdfXmlError::PdfProcessing(format!("InkList 不是数组: {}", e)))?;
                let mut gestures = Vec::new();
                for gesture in outer {
                    let points = Self::resolve_object(document, gesture)?
                        .as_array()
                        .map_err(|e| {
                            PdfXmlError::PdfProcessing(format!("InkList 子项不是数组: {}", e))
                        })?;
                    let values = points
                        .iter()
                        .filter_map(Self::object_number)
                        .collect::<Vec<_>>();
                    gestures.push(Self::numbers_to_pairs(&values, ";"));
                }
                Ok(Some(gestures))
            }
            Err(_) => Ok(None),
        }
    }

    // 读线宽：先看 `/BS` 字典里的 `/W`，没有时退回旧的 `/Border` 数组的第 3 个数。
    // 两处都没有时返回 `None`，默认值由调用方按注释类型决定。
    pub(in crate::pdf) fn annotation_width(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<Option<f32>> {
        if let Ok(bs) = dict.get(b"BS") {
            let bs_dict = Self::resolve_object(document, bs)?
                .as_dict()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("BS 不是字典: {}", e)))?;
            if let Some(width) = Self::dict_number(document, bs_dict, b"W")? {
                return Ok(Some(width as f32));
            }
        }

        if let Ok(border) = dict.get(b"Border") {
            let values = Self::resolve_object(document, border)?
                .as_array()
                .map_err(|e| PdfXmlError::PdfProcessing(format!("Border 不是数组: {}", e)))?;
            if values.len() >= 3 {
                if let Some(width) = Self::object_number(&values[2]) {
                    return Ok(Some(width as f32));
                }
            }
        }

        Ok(None)
    }

    // 读 `/LE` 数组：第一个是起点（XFDF 的 `head`）的端点样式，第二个是终点（`tail`）的。没写就是两个空串。
    pub(in crate::pdf) fn line_ending_styles(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<(String, String)> {
        match dict.get(b"LE") {
            Ok(obj) => {
                let values = Self::resolve_object(document, obj)?
                    .as_array()
                    .map_err(|e| PdfXmlError::PdfProcessing(format!("LE 不是数组: {}", e)))?;
                let head = values
                    .first()
                    .and_then(Self::object_name)
                    .unwrap_or_default();
                let tail = values
                    .get(1)
                    .and_then(Self::object_name)
                    .unwrap_or_default();
                Ok((head, tail))
            }
            Err(_) => Ok((String::new(), String::new())),
        }
    }

    // 弹窗的父注释名字：顺着 `/Parent` 找到父注释，取它的 `/NM`。
    pub(in crate::pdf) fn popup_parent_name(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
    ) -> Result<Option<String>> {
        let parent = match dict.get(b"Parent") {
            Ok(obj) => Self::resolve_object(document, obj)?,
            Err(_) => return Ok(None),
        };
        let parent_dict = parent
            .as_dict()
            .map_err(|e| PdfXmlError::PdfProcessing(format!("Popup Parent 不是字典: {}", e)))?;
        Self::dict_string(document, parent_dict, b"NM")
    }
}
