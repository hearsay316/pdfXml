//! pdfpeek：把 PDF 里每条注释的字典和外观流打印出来。
//!
//! 它给 `tools/compare_pdfs.py` 提供可比对的文本：两份 PDF 各打印一遍，
//! 再逐条比较注释的字典和外观流。
//!
//! 用法：`pdfpeek <PDF 路径> [每个值最多显示几个字符] [all]`
//! 第三个参数写 `all` 时列出所有注释，不写时只列自由文本。
use lopdf::Object;
use std::process::ExitCode;

/// 取出对象里给人看的文本。字符串按原样解码，其余类型用调试格式。
fn text_of(doc: &lopdf::Document, value: &Object) -> String {
    let resolved = match value {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(value),
        other => other,
    };
    match resolved {
        Object::String(bytes, _) => String::from_utf8_lossy(bytes).into_owned(),
        other => format!("{other:?}"),
    }
}

/// 外观流 `/AP` 的 `/N` 解压后的内容。读不到时返回 None。
fn appearance_content(doc: &lopdf::Document, value: &Object) -> Option<String> {
    let normal = value.as_dict().ok()?.get(b"N").ok()?;
    let stream = doc.get_object(normal.as_reference().ok()?).ok()?.as_stream().ok()?;
    let content = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    Some(String::from_utf8_lossy(&content).into_owned())
}

fn run() -> Result<(), String> {
    let mut arguments = std::env::args().skip(1);
    let path = arguments.next().ok_or("用法: pdfpeek <PDF 路径> [每个值最多显示几个字符] [all]")?;
    let limit: usize = arguments
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(400);
    let every_annotation = arguments.next().as_deref() == Some("all");

    let doc = lopdf::Document::load(&path).map_err(|error| format!("读不了 {path}: {error}"))?;
    let mut count = 0;
    for (id, object) in doc.objects.iter() {
        let Ok(dict) = object.as_dict() else {
            continue;
        };
        let name_of = |key: &[u8]| {
            dict.get(key)
                .ok()
                .and_then(|value| value.as_name().ok())
                .and_then(|name| std::str::from_utf8(name).ok())
                .map(str::to_owned)
        };
        let is_annotation = name_of(b"Type").as_deref() == Some("Annot");
        let subtype = name_of(b"Subtype").unwrap_or_default();
        if !is_annotation || (!every_annotation && subtype != "FreeText") {
            continue;
        }
        count += 1;
        println!("--- {subtype} in object {id:?} ---");
        for (key, value) in dict.iter() {
            let key = String::from_utf8_lossy(key).into_owned();
            let text = if key == "AP" {
                match appearance_content(&doc, value) {
                    Some(content) => {
                        let shown: String = content.chars().take(limit).collect();
                        format!(
                            "  AP/N content ({} chars): {}",
                            content.chars().count(),
                            shown.replace('\n', " | ")
                        )
                    }
                    None => format!("  AP: {}", text_of(&doc, value)),
                }
            } else {
                let text = text_of(&doc, value);
                format!("  {key}: {}", text.chars().take(limit).collect::<String>())
            };
            println!("{text}");
        }
    }
    println!("annotations listed: {count}");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
