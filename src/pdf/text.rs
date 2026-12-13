//! 文字在 PDF 里的编码。

use super::*;

pub(in crate::pdf) fn pdf_text_string(value: &str) -> lopdf::Object {
    if value.is_ascii() {
        lopdf::Object::string_literal(value)
    } else {
        lopdf::Object::String(to_utf16be(value), lopdf::StringFormat::Hexadecimal)
    }
}

pub(in crate::pdf) fn contains_chinese(s: &str) -> bool {
    // 这是一个很实用的小判断：
    // 如果内容里有中文，就不能完全按简单西文字体那套方式处理。
    // 后面的 FreeText 渲染、编码和字体选择都会用到它。
    s.chars().any(|c| {
        matches!(c,
            '\u{4E00}'..='\u{9FFF}' |
            '\u{3400}'..='\u{4DBF}' |
            '\u{3000}'..='\u{303F}' |
            '\u{FF00}'..='\u{FFEF}'
        )
    })
}

pub(in crate::pdf) fn to_utf16be(s: &str) -> Vec<u8> {
    // PDF 里如果直接写中文，常常需要转成 UTF-16BE。
    // 可以简单理解成：把字符串变成 PDF 更容易正确识别的字节格式。
    let mut result = Vec::with_capacity(s.len() * 2 + 2);
    result.push(0xFE);
    result.push(0xFF);
    for ch in s.encode_utf16() {
        result.push((ch >> 8) as u8);
        result.push((ch & 0xFF) as u8);
    }
    result
}

/// PDFDocEncoding 的单个码位（PDF 32000-1 表 D.2）。没有定义的码位按 U+FFFD 处理。
pub(in crate::pdf) fn pdf_doc_encoding_char(byte: u8) -> char {
    match byte {
        0x00..=0x17 | 0x20..=0x7F => byte as char,
        0x18 => '\u{02D8}',
        0x19 => '\u{02C7}',
        0x1A => '\u{02C6}',
        0x1B => '\u{02D9}',
        0x1C => '\u{02DD}',
        0x1D => '\u{02DB}',
        0x1E => '\u{02DA}',
        0x80 => '\u{2022}',
        0x81 => '\u{2020}',
        0x82 => '\u{2021}',
        0x83 => '\u{2026}',
        0x84 => '\u{2014}',
        0x85 => '\u{2013}',
        0x86 => '\u{02C6}',
        0x87 => '\u{2030}',
        0x88 => '\u{2122}',
        0x89 => '\u{2039}',
        0x8A => '\u{203A}',
        // 0xA0–0xFF 与 Latin-1 相同；0x1F 和 0x8B–0x9F 没有定义。
        0xA0..=0xFF => byte as char,
        _ => '\u{FFFD}',
    }
}

/// 把没有 BOM 的 PDF 字节串解码成文本。
///
/// 顺序是：合法的 UTF-8 多字节序列 → UTF-8；否则按规范的 PDFDocEncoding；
/// 都不行时保留字节并用 U+FFFD 代替解不出的部分。纯 ASCII 三种结果相同。
pub(crate) fn decode_pdf_text_bytes(bytes: &[u8]) -> String {
    if bytes.is_ascii() {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let mut text = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            0x00..=0x17 => text.push(byte as char),
            0x18..=0xFF => text.push(pdf_doc_encoding_char(byte)),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_contains_chinese() {
        assert!(contains_chinese("Hello 世界"));
        assert!(!contains_chinese("Hello World"));
    }

    #[test]
    fn test_to_utf16be() {
        let bytes = to_utf16be("你好");
        assert_eq!(bytes[0], 0xFE);
        assert_eq!(bytes[1], 0xFF);
        assert_eq!(bytes.len(), 6);
    }
}
