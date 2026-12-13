//! 表单字段：`fields` 里的每个 `field`，连同它的值和嵌套的子字段。

use super::*;

impl Context<'_> {
    pub(super) fn fields(&mut self, node: &XmlNode, output: &mut Vec<XfdfField>) -> Result<()> {
        for child in node.elements() {
            if child.local == "field" && self.is_xfdf(child) {
                output.push(self.field(child)?);
            } else {
                self.issue(
                    child,
                    XfdfDiagnosticCode::UnsupportedStructure,
                    "表单区域只支持 field；该元素没有转换为表单数据",
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn field(&mut self, node: &XmlNode) -> Result<XfdfField> {
        let name = match node.attrs.get("name") {
            Some(name) => name.clone(),
            None => {
                self.issue(
                    node,
                    XfdfDiagnosticCode::MissingAttribute,
                    "field 缺少 name，使用空名称",
                )?;
                String::new()
            }
        };
        for key in node.attrs.keys().filter(|k| {
            k.as_str() != "name" && !k.starts_with("xmlns") && k.as_str() != "xml:space"
        }) {
            self.issue(
                node,
                XfdfDiagnosticCode::UnsupportedStructure,
                format!("field 的扩展属性 {key} 没有独立字段映射"),
            )?;
        }
        if !node.direct_text().trim().is_empty() {
            self.issue(
                node,
                XfdfDiagnosticCode::UnsupportedStructure,
                "field 的直接文本不属于 value，未作为字段值导入",
            )?;
        }
        let mut field = XfdfField {
            name,
            ..XfdfField::default()
        };
        for child in node.elements() {
            match child.local.as_str() {
                "value" if self.is_xfdf(child) => {
                    if child.elements().next().is_some() {
                        self.issue(
                            child,
                            XfdfDiagnosticCode::UnsupportedStructure,
                            "value 内的标记转为纯文本",
                        )?;
                    }
                    let value = child.text();
                    if field.value.is_none() {
                        field.value = Some(value);
                    } else {
                        field.additional_values.push(value);
                    }
                }
                "field" if self.is_xfdf(child) => field.children.push(self.field(child)?),
                _ => self.issue(
                    child,
                    XfdfDiagnosticCode::UnsupportedStructure,
                    "不支持的表单子元素没有转换为表单数据",
                )?,
            }
        }
        Ok(field)
    }
}
