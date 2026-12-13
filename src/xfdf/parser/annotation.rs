//! 读一条注释元素：收集属性和子元素，交给 `annotation_from_attrs` 建成模型。
//!
//! 建不起来的不让整个文件失败：记一条诊断信息，原始 XML 放进 `unsupported_annotations`。
//! 弹窗在这里递归读入，带上父注释的名字。

use super::*;

impl Context<'_> {
    // 解析一条注释。`node` 是注释元素；弹窗会带 `parent`，里面是父注释的名字和属性。
    //
    // 能建的交给 annotation_from_attrs；建不起来的（属性矛盾、链接目标不合法……）
    // 不让整个文件失败，而是记一条诊断信息，把原始 XML 放进 unsupported_annotations，XFDF 往返时不丢。
    pub(super) fn annotation(
        &mut self,
        node: &XmlNode,
        output: &mut XfdfDocument,
        parent: Option<(&str, &HashMap<String, String>)>,
    ) -> Result<()> {
        // 每条注释（包括没实现的类型）都计数，避免用大量不支持的注释绕过上限。
        self.annotation_count += 1;
        if self.annotation_count > self.options.max_annotations {
            return Err(invalid("注释数量超过限制"));
        }
        if !self.is_xfdf(node)
            || !is_annotation_tag(&node.local)
            || matches!(node.local.as_str(), "fileattachment" | "sound" | "widget")
        {
            self.issue(
                node,
                XfdfDiagnosticCode::UnsupportedAnnotation,
                format!(
                    "{} 未实现 PDF 转换，保留原始 XML 供 XFDF 往返使用",
                    node.local
                ),
            )?;
            output.unsupported_annotations.push(node.xml());
            return Ok(());
        }
        let mut attrs = node
            .attrs
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<HashMap<_, _>>();
        for key in node.attrs.keys() {
            if let Some((prefix, _)) = key.split_once(':') {
                if !matches!(prefix, "xml" | "xmlns") {
                    let declaration = format!("xmlns:{prefix}");
                    if let Some(namespace) = node.namespaces.get(&declaration) {
                        attrs
                            .entry(declaration)
                            .or_insert_with(|| namespace.clone());
                    }
                }
            }
        }
        if let Some((parent_name, parent_attrs)) = parent {
            attrs
                .entry("parent".into())
                .or_insert_with(|| parent_name.to_string());
            attrs.entry("page".into()).or_insert_with(|| {
                parent_attrs
                    .get("page")
                    .cloned()
                    .unwrap_or_else(|| "0".into())
            });
        }
        let has_popup = node
            .elements()
            .any(|n| n.local == "popup" && self.is_xfdf(n));
        if has_popup {
            attrs
                .entry("name".into())
                .or_insert_with(|| format!("pdfxml-parent-{}", node.offset));
        }
        self.validate_attrs(node, &mut attrs)?;
        let direct_text = node.direct_text();
        let mut contents =
            decode_escaped_text(&direct_text).unwrap_or_else(|| direct_text.trim().to_string());
        let mut has_contents = false;
        let mut popups = Vec::new();
        for (index, child) in node.elements().enumerate() {
            if !self.is_xfdf(child) {
                attrs.insert(format!("_xml:{index}"), child.xml());
                self.issue(
                    child,
                    XfdfDiagnosticCode::PreservedExtension,
                    "非 XFDF 命名空间的子元素保留为 XML 扩展",
                )?;
                continue;
            }
            match child.local.as_str() {
                "contents" => {
                    if has_contents {
                        return Err(invalid("注释包含重复的 contents 元素"));
                    }
                    has_contents = true;
                    if child.elements().next().is_some() {
                        self.issue(
                            child,
                            XfdfDiagnosticCode::UnsupportedStructure,
                            "contents 的嵌套标记被转换为纯文本；请使用 contents-richtext 保存样式",
                        )?;
                    }
                    let child_text = child.text();
                    contents = decode_escaped_text(&child_text).unwrap_or(child_text);
                    attrs.insert("_contents-present".into(), "1".into());
                }
                "contents-richtext" => {
                    attrs.insert(
                        child.local.clone(),
                        if child.elements().next().is_some() {
                            child.inner_xml()
                        } else {
                            child.text()
                        },
                    );
                }
                "defaultstyle" | "defaultappearance" if node.local == "freetext" => {
                    attrs.insert(child.local.clone(), child.text());
                }
                "imagedata" if node.local == "stamp" => {
                    attrs.insert(child.local.clone(), child.text());
                }
                "inklist" if node.local == "ink" => {
                    let mut gestures = Vec::new();
                    for gesture in child.elements() {
                        if gesture.local == "gesture" && self.is_xfdf(gesture) {
                            gestures.push(gesture.text().trim().to_string());
                        } else {
                            self.issue(
                                gesture,
                                XfdfDiagnosticCode::UnsupportedStructure,
                                "inklist 的非 gesture 子元素没有转换为墨迹路径",
                            )?;
                        }
                    }
                    attrs.insert("_inklist".into(), gestures.join("\u{1b}"));
                }
                "popup" => popups.push(child),
                "Dest" | "OnActivation" if node.local == "link" => {}
                "vertices" if matches!(node.local.as_str(), "polygon" | "polyline") => {
                    // 子元素写法（规范、WebViewer、Acrobat）：分号分隔的 x,y 对。
                    let text = child.text();
                    match normalize_vertices(&text) {
                        Some(normalized) => {
                            if let Some(attribute) = attrs.get("vertices") {
                                if normalize_vertices(attribute).as_deref()
                                    != Some(normalized.as_str())
                                {
                                    self.issue(
                                        node,
                                        XfdfDiagnosticCode::InvalidAttribute,
                                        "vertices 子元素与同名属性不一致，优先使用子元素",
                                    )?;
                                }
                                attrs.remove("vertices");
                            }
                            attrs.insert("_vertices".into(), normalized);
                        }
                        None => self.issue(
                            child,
                            XfdfDiagnosticCode::InvalidAttribute,
                            "vertices 子元素不是成对的坐标，忽略；可能影响 PDF 转换",
                        )?,
                    }
                }
                _ => {
                    attrs.insert(format!("_xml:{index}"), child.xml());
                    self.issue(
                        child,
                        XfdfDiagnosticCode::PreservedExtension,
                        "未实现的注释子元素保留为 XML 扩展；不保证 PDF 映射",
                    )?;
                }
            }
        }
        let built =
            annotation_from_attrs(&node.local, &attrs, &contents).and_then(|mut annotation| {
                if let Annotation::Link(link) = &mut annotation {
                    link.target = link_target(node, self.options)?;
                }
                if let Annotation::FreeText(text) = &mut annotation {
                    if text.callout.is_some() {
                        match text.base.intent.as_deref() {
                            None => text.base.intent = Some("FreeTextCallout".into()),
                            Some("FreeTextCallout") => {}
                            Some(_) => self.issue(
                                node,
                                XfdfDiagnosticCode::InvalidAttribute,
                                "FreeText callout 与 intent 不一致；保留原意图并写入引出线",
                            )?,
                        }
                    }
                }
                Ok(annotation)
            });
        match built {
            Ok(annotation) => {
                if matches!(&annotation, Annotation::Link(link) if link.target.is_none()) {
                    self.issue(
                        node,
                        XfdfDiagnosticCode::MissingAttribute,
                        "Link 没有目标，仅保留不可跳转的链接区域",
                    )?;
                }
                output.annotations.push(annotation);
                for popup in popups {
                    self.annotation(
                        popup,
                        output,
                        Some((attrs.get("name").expect("popup parent name"), &attrs)),
                    )?;
                }
            }
            Err(error) => {
                self.issue(
                    node,
                    XfdfDiagnosticCode::UnsupportedAnnotation,
                    format!("{}；该注释保留为原始 XML，不写入 PDF", error),
                )?;
                output.unsupported_annotations.push(node.xml());
            }
        }
        Ok(())
    }
}
