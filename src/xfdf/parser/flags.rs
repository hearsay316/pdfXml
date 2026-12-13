//! 三个属性值的读和写：`flags`、`dashes`，以及“一串数字对不对”。

// 解析注释的 `flags` 属性，返回 PDF 的标志位。支持三种写法：
// 逗号或空白分隔的名字（`print,nozoom`，不分大小写）、带 `0x` 的十六进制、
// 以及不带前缀的十六进制（旧版本写出的格式）。空串等价于 0。有不认识的名字就返回 `None`。
pub(in crate::xfdf) fn parse_flags(value: &str) -> Option<u32> {
    let value = value.trim();
    if value.is_empty() {
        return Some(0);
    }
    // 空串按 0 处理；`0x` / `0X` 开头的是带前缀的十六进制。
    // 整串都是十六进制数字时按不带前缀的十六进制解释，这是为了读旧版本写出的 flags。
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        return u32::from_str_radix(hex, 16).ok();
    }
    if value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return u32::from_str_radix(value, 16).ok();
    }
    let mut flags = 0;
    for token in value
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
    {
        flags |= match token.to_ascii_lowercase().as_str() {
            "invisible" => 1,
            "hidden" => 2,
            "print" => 4,
            "nozoom" => 8,
            "norotate" => 16,
            "noview" => 32,
            "readonly" | "read-only" => 64,
            "locked" => 128,
            "togglenoview" => 256,
            "lockedcontents" => 512,
            _ => return None,
        };
    }
    Some(flags)
}

// 把标志位写回 XFDF 的 `flags` 属性：十个已知的位写成逗号分隔的名字（`print,nozoom`）。
// 出现未知位时改写成 `0x` 十六进制，保证一个位都不丢。
pub(in crate::xfdf) fn flags_string(flags: u32) -> String {
    if flags & !1023 != 0 {
        return format!("0x{flags:X}");
    }
    [
        "invisible",
        "hidden",
        "print",
        "nozoom",
        "norotate",
        "noview",
        "readonly",
        "locked",
        "togglenoview",
        "lockedcontents",
    ]
    .iter()
    .enumerate()
    .filter(|(bit, _)| flags & (1 << bit) != 0)
    .map(|(_, name)| *name)
    .collect::<Vec<_>>()
    .join(",")
}

// 解析 `dashes` 属性：逗号分隔的数字。空串表示空数组（实线）。
// 其余情况要求每个数都非负且有限，并且至少有一个正数，否则画不出可见的虚线，返回 `None`。
pub(in crate::xfdf) fn parse_dashes(value: &str) -> Option<Vec<f32>> {
    let values = if value.trim().is_empty() {
        Vec::new()
    } else {
        value
            .split(',')
            .map(|v| v.trim().parse::<f32>())
            .collect::<std::result::Result<Vec<_>, _>>()
            .ok()?
    };
    (values.iter().all(|n| n.is_finite() && *n >= 0.0)
        && (values.is_empty() || values.iter().any(|n| *n > 0.0)))
    .then_some(values)
}

pub(super) fn valid_numbers(value: &str, group: usize, multiple: bool) -> bool {
    let values = value.split(',').collect::<Vec<_>>();
    !values.is_empty()
        && if multiple {
            values.len() % group == 0
        } else {
            values.len() == group
        }
        && values
            .iter()
            .all(|v| v.trim().parse::<f32>().is_ok_and(f32::is_finite))
}
