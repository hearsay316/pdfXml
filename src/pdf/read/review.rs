//! 回复关系和状态：`/IRT`、`/RT`、`/State`、`/StateModel`。读出来存进 `extra`，写回 PDF 时不写。

use super::*;

impl PdfAnnotationExporter {
    /// 回复关系、状态和旋转。这里只读进 `extra`，XFDF 往返不丢；写回 PDF 的回复关联是后续工作。
    pub(in crate::pdf) fn read_review_fields(
        document: &lopdf::Document,
        dict: &lopdf::Dictionary,
        extra: &mut HashMap<String, String>,
    ) -> Result<()> {
        if let Some(rotation) = Self::dict_integer(document, dict, b"Rot")?.filter(|r| *r != 0) {
            extra.insert("rotation".into(), rotation.to_string());
        }
        if let Ok(irt) = dict.get(b"IRT") {
            // /IRT 可能是指向父注释的引用，也可能是一份内嵌的父注释副本；两种都取它的 /NM。
            let parent = Self::resolve_object(document, irt)?;
            let name = match parent {
                lopdf::Object::Dictionary(parent) => Self::dict_string(document, parent, b"NM")?,
                other => Self::object_string(other),
            };
            if let Some(name) = name.filter(|n| !n.is_empty()) {
                extra.insert("inreplyto".into(), name);
            }
        }
        if let Some(reply_type) = Self::dict_name_or_string(document, dict, b"RT")? {
            // WebViewer 判断分组用的是小写的 `group`（大小写敏感），PDF 规范里的名字是 `/Group`。
            let reply_type = if reply_type == "Group" {
                "group".to_string()
            } else {
                reply_type
            };
            extra.insert("replyType".into(), reply_type);
        }
        if let Some(state) = Self::dict_string(document, dict, b"State")? {
            extra.insert("state".into(), state);
        }
        if let Some(model) = Self::dict_string(document, dict, b"StateModel")? {
            extra.insert("statemodel".into(), model);
        }
        Ok(())
    }
}
