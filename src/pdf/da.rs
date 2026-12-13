//! 默认外观串（`/DA`）和默认样式串（`/DS`）的解析和改写。
//!
//! 默认外观串是 PDF 自带的一行设置，比如 `/Helv 12 Tf 1 0 0 rg`：用什么字体字号、用什么颜色。
//! 默认样式串是 WebViewer 加的一项，写法像 CSS，比如 `font: Helvetica 12pt; color: #ff0000;`。

use super::*;

// 正则表达式缓存 - 避免每次调用都重新编译
pub(in crate::pdf) static FONT_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"/[A-Za-z][A-Za-z0-9_-]*\s+\d+(\.\d+)?\s*Tf").unwrap());

pub(in crate::pdf) static FILL_COLOR_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:\d*\.?\d+\s+){2}\d*\.?\d+\s+rg").unwrap());

pub(in crate::pdf) static STROKE_COLOR_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?:\d*\.?\d+\s+){2}\d*\.?\d+\s+RG").unwrap());

pub(in crate::pdf) static FILL_COLOR_CAPTURE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\d*\.?\d+)\s+(\d*\.?\d+)\s+(\d*\.?\d+)\s+rg").unwrap());

pub(in crate::pdf) static STROKE_COLOR_CAPTURE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\d*\.?\d+)\s+(\d*\.?\d+)\s+(\d*\.?\d+)\s+RG").unwrap());

pub(in crate::pdf) static ANY_COLOR_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\d*\.?\d+)\s+(\d*\.?\d+)\s+(\d*\.?\d+)\s+r[gG]").unwrap());

pub(in crate::pdf) static FONT_SIZE_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"/[A-Za-z][A-Za-z0-9_-]*\s+(\d+(?:\.\d+)?)\s*Tf").unwrap());

pub(in crate::pdf) static FONT_NAME_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"/([^\s/]+)\s+\d+(?:\.\d+)?\s*Tf").unwrap());

// 把默认外观串（DA）里的字体换成 `new_font`，字号保留。
// 串里没有字体时在末尾补一个 12 号的；空串直接变成 `/字体 12 Tf`。
pub(in crate::pdf) fn replace_font_in_da(da: &str, new_font: &str) -> String {
    let trimmed = da.trim();
    if let Some(m) = FONT_PATTERN.find(trimmed) {
        let original = m.as_str();
        let parts: Vec<&str> = original.split_whitespace().collect();
        if parts.len() >= 3 {
            let size = parts[parts.len() - 2];
            let prefix = trimmed[..m.start()].trim_end();
            if prefix.is_empty() {
                format!("{} {} Tf", new_font, size)
            } else {
                format!("{} {} {} Tf", prefix, new_font, size)
            }
        } else {
            trimmed.to_string()
        }
    } else if trimmed.is_empty() {
        format!("{} 12 Tf", new_font)
    } else {
        format!("{} {} 12 Tf", trimmed, new_font)
    }
}

// 把文字颜色写进默认外观串：替换已有的填充色操作符 `rg` 和描边色操作符 `RG`，没有就加上。
// `text_color` 没给或解析不了时，只去掉首尾空白就返回。
pub(in crate::pdf) fn apply_text_color_to_da(da: &str, text_color: Option<&str>) -> String {
    let Some(text_color) = text_color else {
        return da.trim().to_string();
    };
    let Some(color) = Color::from_hex(text_color) else {
        return da.trim().to_string();
    };

    let trimmed = da.trim();
    let replacement_rg = format!("{} {} {} rg", color.r, color.g, color.b);
    let replacement_rg_stroke = format!("{} {} {} RG", color.r, color.g, color.b);

    let with_fill = if FILL_COLOR_PATTERN.is_match(trimmed) {
        FILL_COLOR_PATTERN
            .replace_all(trimmed, replacement_rg.as_str())
            .to_string()
    } else if trimmed.is_empty() {
        replacement_rg.clone()
    } else {
        format!("{} {}", trimmed, replacement_rg)
    };

    if STROKE_COLOR_PATTERN.is_match(&with_fill) {
        STROKE_COLOR_PATTERN
            .replace_all(&with_fill, replacement_rg_stroke.as_str())
            .to_string()
    } else {
        format!("{} {}", replacement_rg_stroke, with_fill)
    }
}

// 从正则的三个捕获组里取出颜色分量，有一个不是数字就返回 `None`。
pub(in crate::pdf) fn parse_da_color_captures(caps: &regex::Captures) -> Option<(f32, f32, f32)> {
    Some((
        caps.get(1)?.as_str().parse().ok()?,
        caps.get(2)?.as_str().parse().ok()?,
        caps.get(3)?.as_str().parse().ok()?,
    ))
}

// 默认外观串里的填充色（第一个 `rg`）；没有时退回描边色（`RG`），再没有就是黑色。
pub(in crate::pdf) fn extract_fill_color_from_da(da: &str) -> (f32, f32, f32) {
    if let Some(caps) = FILL_COLOR_CAPTURE.captures(da) {
        if let Some(color) = parse_da_color_captures(&caps) {
            return color;
        }
    }

    STROKE_COLOR_CAPTURE
        .captures(da)
        .and_then(|caps| parse_da_color_captures(&caps))
        .unwrap_or((0.0, 0.0, 0.0))
}

/// FreeText 的边框色：只认默认外观串里的第一个 `rg`，没有就是“无边框色”。
///
/// WebViewer（12.2.1 实测）读 XFDF 和读 PDF 时都这样取边框色，`RG`、`g`、`k`、`sc` 一概不认。
pub(in crate::pdf) fn border_color_from_da(da: &str) -> Option<(f32, f32, f32)> {
    FILL_COLOR_CAPTURE
        .captures(da)
        .and_then(|caps| parse_da_color_captures(&caps))
}

// 从默认外观串里读出文字颜色，写成 `#RRGGBB`。
// 串里一个颜色操作符都没有时返回 `None`，调用方才能区分“写了黑色”和“没写颜色”这两种情况。
pub(in crate::pdf) fn parse_text_color_from_da_hex(da: &str) -> Option<String> {
    let (r, g, b) = extract_fill_color_from_da(da);
    if r == 0.0 && g == 0.0 && b == 0.0 {
        ANY_COLOR_PATTERN.captures(da)?;
    }

    Some(format!(
        "#{:02X}{:02X}{:02X}",
        (r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (b.clamp(0.0, 1.0) * 255.0).round() as u8,
    ))
}

// 默认外观串里的字号（`Tf` 前面那个数）。没有写、或者不是正数时按 12 算。
pub(in crate::pdf) fn parse_font_size_from_da(da: &str) -> f32 {
    FONT_SIZE_PATTERN
        .captures(da)
        .and_then(|caps| caps.get(1))
        .and_then(|m| m.as_str().parse::<f32>().ok())
        .filter(|size| *size > 0.0)
        .unwrap_or(12.0)
}

pub(in crate::pdf) fn parse_font_resource_name_from_da(da: &str) -> Option<String> {
    // 这一步是在 DA 字符串里找“字体的名字”。
    // 例如 `/Courier 14 Tf` 里，我们要拿到的就是 `Courier`。
    // 后面生成 AP 外观流时，必须用同一个名字，
    // 不然有些 PDF 阅读器会显示成另一种默认字体。
    FONT_NAME_PATTERN
        .captures(da)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str().to_string())
}

// 从 `defaultstyle` 串里读对齐方式：`text-align` 写的是 `center` 得 1，`right` 得 2，
// 其余情况（包括没写）都是 0，也就是左对齐。
pub(in crate::pdf) fn parse_alignment_from_style(style: Option<&str>) -> i32 {
    let Some(style) = style else {
        return 0;
    };

    for segment in style.split(';') {
        let mut parts = segment.splitn(2, ':');
        let property = parts.next().map(|s| s.trim().to_ascii_lowercase());
        let value = parts.next().map(|s| s.trim().to_ascii_lowercase());

        if property.as_deref() == Some("text-align") {
            return match value.as_deref() {
                Some("center") => 1,
                Some("right") => 2,
                _ => 0,
            };
        }
    }

    0
}

/// 从 FreeText 的 `defaultstyle` 串里取出文字颜色（`color:#4E7DE9`）。
///
/// Acrobat 这类工具常常把真正的文字颜色写在 `defaultstyle` 里，同时把默认外观串（`/DA`）里的颜色写成白色，
/// 因为它们指望外观流自己带上颜色。这里的外观流是库自己画的，所以要让样式里的颜色优先于 `/DA` 里的白色，
/// 否则文字会被画成白色，看起来就像没有显示出来。
pub(in crate::pdf) fn parse_color_from_style(style: Option<&str>) -> Option<String> {
    let style = style?;
    for segment in style.split(';') {
        if let Some((property, value)) = segment.split_once(':') {
            if property.trim().eq_ignore_ascii_case("color") {
                let value = value.trim();
                if Color::from_hex(value).is_some() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_alignment_from_style_with_spaces() {
        assert_eq!(
            parse_alignment_from_style(Some("font:12px; text-align: center; color:#000")),
            1
        );
        assert_eq!(parse_alignment_from_style(Some("text-align : right")), 2);
        assert_eq!(parse_alignment_from_style(Some("font-weight:bold")), 0);
    }
}
