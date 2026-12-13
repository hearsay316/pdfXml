//! 把 XFDF 读成注释模型。入口是 `parse`。
//!
//! - `node`：XML 读成节点树
//! - `annotation`：读一条注释元素；`build`：从属性建出模型；`attrs`：属性先检查一遍
//! - `fields`：表单字段；`link`：链接目标；`flags`：`flags`、`dashes` 等属性值
//!
//! 能读的都读，问题记成诊断信息。兼容模式下，一条注释读不了不让整个文件失败。

use super::*;

mod annotation;
mod attrs;
mod build;
mod fields;
mod flags;
mod link;
mod node;

use build::annotation_from_attrs;
use flags::valid_numbers;
use link::link_target;
use node::{read_xml, XmlNode};

pub(super) use flags::{flags_string, parse_dashes, parse_flags};
pub(super) use link::highlight_mode;
pub(super) use node::decode_escaped_text;

fn invalid(message: impl Into<String>) -> PdfXmlError {
    PdfXmlError::InvalidXfdfFormat(message.into())
}

// 一段 XML 能不能按选项读成节点树。写出 XFDF 以后，库用它复查自己的输出，
// 所以手工构造的扩展属性或原始 XML 里要是混进了坏数据，会在返回给调用方之前被发现。
pub(in crate::xfdf) fn check_xml(xml: &str, options: &XfdfParseOptions) -> Result<()> {
    read_xml(xml, options).map(|_| ())
}

// 一次解析过程里累积的状态。
struct Context<'a> {
    options: &'a XfdfParseOptions,
    // 到目前为止的诊断信息，按出现的先后排列。
    diagnostics: Vec<XfdfDiagnostic>,
    // 根元素没有声明命名空间时置位：此时它的子孙即使没有前缀也算作 XFDF（历史兼容格式）。
    allow_unbound: bool,
    annotation_count: usize,
}

impl Context<'_> {
    // 这个元素算不算 XFDF 自己的元素：命名空间是 XFDF 的，或者（根元素没声明命名空间时）自己也没有前缀。
    fn is_xfdf(&self, node: &XmlNode) -> bool {
        node.namespace.as_deref() == Some(XFDF_NAMESPACE)
            || (node.namespace.is_none() && self.allow_unbound)
    }

    // 记录一条诊断信息。只有 PreservedExtension 是 Info 级，其余都是 Warning；
    // 严格模式下 Warning 直接变成错误，整个解析失败。
    fn issue(
        &mut self,
        node: &XmlNode,
        code: XfdfDiagnosticCode,
        message: impl Into<String>,
    ) -> Result<()> {
        let severity = if code == XfdfDiagnosticCode::PreservedExtension {
            XfdfDiagnosticSeverity::Info
        } else {
            XfdfDiagnosticSeverity::Warning
        };
        let diagnostic = XfdfDiagnostic {
            severity,
            code,
            byte_offset: node.offset,
            element: node.local.clone(),
            annotation_name: node.attrs.get("name").cloned(),
            message: message.into(),
        };
        if self.options.mode == XfdfParseMode::Strict && severity == XfdfDiagnosticSeverity::Warning
        {
            return Err(invalid(format!(
                "{:?} <{}> at byte {}: {}",
                code, node.local, node.offset, diagnostic.message
            )));
        }
        self.diagnostics.push(diagnostic);
        Ok(())
    }
}

// 解析入口。先把输入读成节点树，再按 XFDF 的文档结构逐个处理根元素的子元素：
// `fields`、`annots`，增量命令格式的 `add` / `modify` / `delete`，以及 `f`、`ids`。
// 根元素不是 `xfdf`、或者命名空间不是 XFDF 的，直接拒绝。
pub(super) fn parse(xml: &str, options: &XfdfParseOptions) -> Result<XfdfParseReport> {
    let root = read_xml(xml, options)?;
    if root.local != "xfdf"
        || root
            .namespace
            .as_deref()
            .is_some_and(|ns| ns != XFDF_NAMESPACE)
    {
        return Err(invalid("根元素必须是 XFDF 命名空间中的 xfdf"));
    }
    let mut context = Context {
        options,
        diagnostics: Vec::new(),
        allow_unbound: root.namespace.is_none(),
        annotation_count: 0,
    };
    if root.namespace.is_none() {
        context.issue(
            &root,
            XfdfDiagnosticCode::MissingNamespace,
            "缺少 XFDF 命名空间，按历史兼容格式解析",
        )?;
    }
    if !root.direct_text().trim().is_empty() {
        context.issue(
            &root,
            XfdfDiagnosticCode::UnsupportedStructure,
            "xfdf 根元素的直接文本没有文档字段映射",
        )?;
    }
    let mut doc = XfdfDocument {
        xmlns: root.namespace.clone(),
        ..XfdfDocument::default()
    };
    doc.metadata = root
        .attrs
        .iter()
        .filter(|(k, _)| k.as_str() != "xmlns")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for child in root.elements() {
        if !context.is_xfdf(child) {
            context.issue(
                child,
                XfdfDiagnosticCode::PreservedExtension,
                "文档级非 XFDF 扩展保留为原始 XML",
            )?;
            doc.extensions.push(child.xml());
            continue;
        }
        match child.local.as_str() {
            "fields" => context.fields(child, &mut doc.fields)?,
            "annots" => {
                for annotation in child.elements() {
                    context.annotation(annotation, &mut doc, None)?;
                }
            }
            // 增量命令格式：add/modify 里是完整的注释，delete 里只有被删注释的名字。
            "add" | "modify" => {
                for annotation in child.elements() {
                    context.annotation(annotation, &mut doc, None)?;
                }
            }
            "delete" => {
                let ids: Vec<&XmlNode> = child
                    .elements()
                    .filter(|n| n.local == "id" && context.is_xfdf(n))
                    .collect();
                for id in ids {
                    let name = id.text().trim().to_string();
                    if name.is_empty() {
                        context.issue(
                            id,
                            XfdfDiagnosticCode::MissingAttribute,
                            "命令格式的 delete/id 没有注释名，忽略",
                        )?;
                        continue;
                    }
                    doc.deleted_annotation_ids.push(name);
                }
            }
            "f" => {
                if let Some(href) = child.attrs.get("href") {
                    if doc.file_reference.replace(href.clone()).is_some() {
                        return Err(invalid("重复的 f 文档引用"));
                    }
                    for key in child
                        .attrs
                        .keys()
                        .filter(|k| k.as_str() != "href" && !k.starts_with("xmlns"))
                    {
                        context.issue(
                            child,
                            XfdfDiagnosticCode::UnsupportedStructure,
                            format!("f 的属性 {key} 没有独立字段映射"),
                        )?;
                    }
                }
                if child.elements().next().is_some() {
                    context.issue(
                        child,
                        XfdfDiagnosticCode::LegacyStructure,
                        "兼容历史 f/fields 包装：不再将 f 当作表单字段；输出时规范化为根级 fields",
                    )?;
                    for fields in child.elements() {
                        if fields.local == "fields" && context.is_xfdf(fields) {
                            context.fields(fields, &mut doc.fields)?;
                        } else {
                            context.issue(
                                fields,
                                XfdfDiagnosticCode::UnsupportedStructure,
                                "历史 f 包装中只支持 fields",
                            )?;
                        }
                    }
                } else if !child.attrs.contains_key("href") {
                    context.issue(
                        child,
                        XfdfDiagnosticCode::MissingAttribute,
                        "f 缺少 href，不构建文档引用或虚假表单字段",
                    )?;
                }
            }
            "ids" => {
                if doc.ids.is_some() {
                    return Err(invalid("重复的 ids 元素"));
                }
                for key in child.attrs.keys().filter(|k| {
                    !matches!(k.as_str(), "original" | "modified") && !k.starts_with("xmlns")
                }) {
                    context.issue(
                        child,
                        XfdfDiagnosticCode::UnsupportedStructure,
                        format!("ids 的属性 {key} 没有字段映射"),
                    )?;
                }
                doc.ids = Some(XfdfIds {
                    original: child.attrs.get("original").cloned(),
                    modified: child.attrs.get("modified").cloned(),
                });
            }
            _ => {
                context.issue(
                    child,
                    XfdfDiagnosticCode::PreservedExtension,
                    "文档级未知元素保留为原始 XML；不保证 PDF 映射",
                )?;
                doc.extensions.push(child.xml());
            }
        }
    }
    Ok(XfdfParseReport {
        document: doc,
        diagnostics: context.diagnostics,
    })
}
