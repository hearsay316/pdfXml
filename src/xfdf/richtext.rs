//! 富文本转纯文本。
//!
//! 注释只有富文本、没有正文时，用这里取出纯文本：换行标签和块级标签的结束标签变成换行，
//! 其余标签去掉，再解码实体，每行里的连续空白压成一个空格。

use super::*;
use once_cell::sync::Lazy;
use regex::Regex;

// 正则表达式缓存 - 用于富文本解析
static HTML_BREAKS_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)<\s*br\s*/?\s*>").unwrap());

static HTML_BLOCKS_PATTERN: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?is)</\s*(p|div|li|tr|h[1-6])\s*>").unwrap());

static HTML_TAGS_PATTERN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?is)<[^>]+>").unwrap());

/// 把 `&#x8FD8;` / `&#24584;` 这类数字字符引用还原成真实字符。
fn decode_numeric_entities(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find("&#") {
        result.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        let Some(end) = tail.find(';') else {
            // 没有分号，说明不是字符引用，原样保留。
            result.push_str("&#");
            rest = tail;
            continue;
        };

        let entity = &tail[..end];
        let parsed = if let Some(hex) = entity.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            entity.parse::<u32>().ok()
        };

        match parsed.and_then(char::from_u32) {
            Some(character) => {
                result.push(character);
                rest = &tail[end + 1..];
            }
            None => {
                result.push_str("&#");
                rest = tail;
            }
        }
    }

    result.push_str(rest);
    result
}

// 从富文本里提取纯文本，用在注释只有富文本、没有正文的场合。
// 换行标签和块级标签的结束标签变成换行，其余标签去掉，再解码实体；每行里的连续空白压成一个空格。
pub(super) fn extract_plain_text_from_richtext(input: &str) -> String {
    // 有些 XFDF 会把内容放在富文本里，里面带 HTML 标签。
    // 这里尽量保留换行/段落语义，再做基础实体解码。
    let normalized_breaks = HTML_BREAKS_PATTERN.replace_all(input, "\n").to_string();
    let normalized_blocks = HTML_BLOCKS_PATTERN
        .replace_all(&normalized_breaks, "\n")
        .to_string();
    let no_tags = HTML_TAGS_PATTERN
        .replace_all(&normalized_blocks, "")
        .to_string();
    let decoded = decode_numeric_entities(&no_tags)
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");

    // 上游工具可能把换行写成字面 `\n`；先还原成真实换行再按行整理。
    let decoded = parser::decode_escaped_text(&decoded).unwrap_or(decoded);

    decoded
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_extract_plain_text_from_richtext_preserves_line_breaks() {
        let rich = "<body><p>Hello&nbsp;world</p><div>Second<br/>line &amp; more</div></body>";
        let text = extract_plain_text_from_richtext(rich);
        assert_eq!(text, "Hello world\nSecond\nline & more");
    }
}
