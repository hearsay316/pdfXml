//! XFDF 把坐标写成逗号分隔的字符串，PDF 里是数字数组。这里做转换。

use super::*;

impl PdfAnnotationExporter {
    // 把 XFDF 的 `coords`（`x1,y1,…,x4,y4`，每 8 个数是一个四边形）转成 PDF 的 `/QuadPoints` 数组。
    // 个数不是 8 的倍数、或者有解析不了的数时不写这个字段，并告警。
    pub(in crate::pdf) fn parse_quadpoints(coords: &str) -> Option<lopdf::Object> {
        let parts: Vec<&str> = coords.split(',').collect();
        if parts.len() < 8 || !parts.len().is_multiple_of(8) {
            warn!("无效的 QuadPoints 坐标数: {} (需要是8的倍数)", parts.len());
            return None;
        }
        let values: Vec<lopdf::Object> = parts
            .iter()
            .filter_map(|s| {
                s.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (*v as f32).is_finite())
            })
            .map(number)
            .collect();
        if values.len() == parts.len() {
            Some(lopdf::Object::Array(values))
        } else {
            None
        }
    }

    // 解析 `x,y` 形式的一个点。
    pub(in crate::pdf) fn parse_point(point_str: &str) -> Option<(f64, f64)> {
        let parts: Vec<&str> = point_str.split(',').collect();
        if parts.len() != 2 {
            return None;
        }
        let x = parts[0].trim().parse::<f64>().ok()?;
        let y = parts[1].trim().parse::<f64>().ok()?;
        Some((x, y))
    }

    pub(in crate::pdf) fn parse_vertices(vertices_str: &str) -> Option<lopdf::Object> {
        // 分隔符：点之间可以是空格或分号，坐标之间是逗号。
        let values: Vec<lopdf::Object> = vertices_str
            .split(|c: char| c == ';' || c.is_whitespace())
            .flat_map(|pair| pair.split(','))
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .map(number)
            .collect();
        if values.is_empty() || !values.len().is_multiple_of(2) {
            return None;
        }
        Some(lopdf::Object::Array(values))
    }

    // 把一笔墨迹（`x,y;x,y;…`）转成 PDF 的点数组。解析不了的点直接跳过；一个点都没有时返回 `None`。
    pub(in crate::pdf) fn parse_ink_gesture(gesture: &str) -> Option<Vec<lopdf::Object>> {
        let points: Vec<lopdf::Object> = gesture
            .split(';')
            .filter_map(|pair| {
                let parts: Vec<&str> = pair.split(',').collect();
                if parts.len() >= 2 {
                    let x = parts[0].trim().parse::<f64>().ok()?;
                    let y = parts[1].trim().parse::<f64>().ok()?;
                    Some(vec![number(x), number(y)])
                } else {
                    None
                }
            })
            .flatten()
            .collect();
        if points.is_empty() {
            None
        } else {
            Some(points)
        }
    }
}
