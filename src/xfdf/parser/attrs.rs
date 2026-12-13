//! 注释元素的属性在解析之前先过一遍。取值无效的属性去掉，并记一条诊断信息。新旧两个写法冲突时，
//! 留下标准的那个。缺 `page` 或 `rect` 时也记一条诊断信息。

use super::*;

impl Context<'_> {
    pub(super) fn validate_attrs(
        &mut self,
        node: &XmlNode,
        attrs: &mut HashMap<String, String>,
    ) -> Result<()> {
        for key in [
            "page",
            "rect",
            "opacity",
            "flags",
            "color",
            "width",
            "align",
            "symbol",
            "highlight",
            "fringe",
            "coords",
            "start",
            "end",
            "callout",
            "head",
            "dashes",
            "intent",
            "IT",
        ] {
            if !is_known_attr(&node.local, key) {
                continue;
            }
            let Some(value) = attrs.get(key) else {
                continue;
            };
            let valid = match key {
                "page" => value
                    .parse::<usize>()
                    .is_ok_and(|p| p <= self.options.max_page_index),
                "rect" => Rect::from_string(value).is_some(),
                "opacity" => value
                    .parse::<f32>()
                    .is_ok_and(|n| n.is_finite() && (0.0..=1.0).contains(&n)),
                "width" => value
                    .parse::<f32>()
                    .is_ok_and(|n| n.is_finite() && n >= 0.0),
                "flags" => parse_flags(value).is_some(),
                "color" => Color::from_hex(value).is_some(),
                "align" => value.parse::<i32>().is_ok_and(|n| (0..=2).contains(&n)),
                "symbol" => matches!(value.as_str(), "None" | "P"),
                "highlight" => highlight_mode(Some(value)).is_ok(),
                "fringe" => Rect::from_string(value)
                    .is_some_and(|r| [r.left, r.bottom, r.right, r.top].iter().all(|n| *n >= 0.0)),
                "coords" => valid_numbers(value, 8, true),
                "start" | "end" => valid_numbers(value, 2, false),
                "callout" => CalloutLine::from_string(value).is_some(),
                "head" if node.local == "freetext" => LineEndingStyle::from_name(value).is_some(),
                "dashes" => parse_dashes(value).is_some(),
                "intent" | "IT" => {
                    !value.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control())
                }
                _ => true,
            };
            if !valid {
                if key == "callout" && value.trim().is_empty() {
                    // WebViewer 对没有引出线的自由文本会写 callout=""，等价于没给。
                    attrs.remove(key);
                    continue;
                }
                self.issue(
                    node,
                    XfdfDiagnosticCode::InvalidAttribute,
                    format!("无效属性 {key}={value:?}，使用默认值；可能影响 PDF 转换"),
                )?;
                attrs.remove(key);
            }
        }
        for (standard, legacy) in [
            ("intent", "IT"),
            ("style", "border-style"),
            ("interior-color", "interiorcolor"),
        ] {
            if !is_known_attr(&node.local, standard) {
                continue;
            }
            if let (Some(a), Some(b)) = (attrs.get(standard), attrs.get(legacy)) {
                if a != b {
                    self.issue(
                        node,
                        XfdfDiagnosticCode::InvalidAttribute,
                        format!("{standard} 与 {legacy} 冲突，优先使用 {standard}"),
                    )?;
                }
            }
        }
        for key in ["style", "border-style"] {
            if is_known_attr(&node.local, key) {
                if let Some(value) = attrs.get(key) {
                    if BorderStyle::from_name(value).is_none() {
                        self.issue(
                            node,
                            XfdfDiagnosticCode::PreservedExtension,
                            format!(
                                "{key} 不是已支持的边框样式，作为扩展保留；不生成相应 PDF 边框"
                            ),
                        )?;
                    }
                }
            }
        }
        for key in ["page", "rect"] {
            if !attrs.contains_key(key) && !node.attrs.contains_key(key) {
                self.issue(
                    node,
                    XfdfDiagnosticCode::MissingAttribute,
                    format!("{} 缺少 {key}，转换为 PDF 时使用默认值", node.local),
                )?;
            }
        }
        Ok(())
    }
}
