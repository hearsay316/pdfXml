//! 把一段 XML 读成节点树。
//!
//! `read_xml` 是入口：按选项限制输入大小、节点数量和嵌套深度，不加载外部实体。
//! `XmlNode` 是读出来的元素，解析器只认它，不直接碰 quick-xml 的事件。

use super::*;
use quick_xml::escape::EscapeError;
use quick_xml::events::Event;
use quick_xml::NsReader;
use std::collections::{BTreeMap, BTreeSet};

/// 解析出来的一个 XML 元素。
#[derive(Debug)]
pub(super) struct XmlNode {
    /// 源文件里写出来的名字，带前缀，例如 `pdf:custom`。
    pub(super) name: String,
    /// 去掉前缀后的本地名，例如 `highlight`。XFDF 的结构判断都用它。
    pub(super) local: String,
    /// 解析后的命名空间地址；元素没有前缀、也没声明默认命名空间时是 `None`。
    pub(super) namespace: Option<String>,
    /// 属性，键是源文件里的写法（带前缀，例如 `xml:space`）。按名字排序，所以输出稳定。
    pub(super) attrs: BTreeMap<String, String>,
    /// 这个元素的作用域里生效的命名空间声明（含从祖先继承的）。
    pub(super) namespaces: BTreeMap<String, String>,
    /// 子节点，保持文档顺序：文本和子元素交错。
    pub(super) children: Vec<XmlPart>,
    /// 元素起始标签在输入里的字节偏移，诊断里的 `byte_offset` 取自这里。
    pub(super) offset: u64,
}

/// 元素的孩子：要么是子元素，要么是一段文本。
#[derive(Debug)]
pub(super) enum XmlPart {
    Element(XmlNode),
    Text(String),
}

impl XmlNode {
    pub(super) fn elements(&self) -> impl Iterator<Item = &XmlNode> {
        self.children.iter().filter_map(|part| match part {
            XmlPart::Element(node) => Some(node),
            _ => None,
        })
    }

    pub(super) fn text(&self) -> String {
        let mut output = String::new();
        for child in &self.children {
            match child {
                XmlPart::Text(text) => output.push_str(text),
                XmlPart::Element(node) => output.push_str(&node.text()),
            }
        }
        output
    }

    pub(super) fn direct_text(&self) -> String {
        self.children
            .iter()
            .filter_map(|part| match part {
                XmlPart::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    pub(super) fn xml(&self) -> String {
        self.render(true)
    }

    fn render(&self, include_scope: bool) -> String {
        let mut attrs = self.attrs.clone();
        if include_scope {
            for (key, value) in &self.namespaces {
                attrs.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
        let attrs = attrs.into_iter().collect::<Vec<_>>();
        let mut xml = format!("<{}{}>", self.name, attrs_to_string(&attrs));
        for child in &self.children {
            match child {
                XmlPart::Text(text) => xml.push_str(&escape_xml_text(text)),
                XmlPart::Element(node) => xml.push_str(&node.render(false)),
            }
        }
        xml.push_str(&format!("</{}>", self.name));
        xml
    }

    pub(super) fn inner_xml(&self) -> String {
        self.children
            .iter()
            .map(|part| match part {
                XmlPart::Text(text) => escape_xml_text(text),
                XmlPart::Element(node) => node.xml(),
            })
            .collect()
    }
}

/// 解码上游工具写在 `<contents>`/富文本里的字面转义（`\n`、`\r`、`\t`）。
///
/// 一些导出工具会把换行写成两个字符 `\` + `n`，而不是真正的换行符。
/// 这里把它们还原成真实字符，否则 PDF 里会原样显示 `\n`。
///
/// 为避免破坏真实的反斜杠，只要出现下面任一情况就整段保持原样：
/// - 转义出现在 Windows 盘符路径里（`C:\new` 的 `\n` 不是换行）；
/// - 出现无法识别的反斜杠序列（正则 `\d`、`\x` 等）。
///
/// 返回 `None` 表示这段文本不需要改写。
pub(in crate::xfdf) fn decode_escaped_text(text: &str) -> Option<String> {
    let mut chars = text.chars().peekable();
    let mut decoded = String::with_capacity(text.len());
    let mut changed = false;
    let mut previous: Option<char> = None;

    while let Some(character) = chars.next() {
        if character != '\\' {
            decoded.push(character);
            previous = Some(character);
            continue;
        }

        let next = *chars.peek()?;
        // `C:\new` / `C:\temp`：盘符后面的反斜杠属于路径，不是转义。
        if next != '\\' && matches!(previous, Some(':')) {
            return None;
        }

        let replacement = match next {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '\\' => '\\',
            '"' => '"',
            '\'' => '\'',
            _ => return None,
        };
        chars.next();
        decoded.push(replacement);
        previous = Some(replacement);
        changed = true;
    }

    changed.then_some(decoded)
}

// XML 1.0 允许出现在文档里的字符范围。控制字符里只允许制表、换行、回车。
fn check_xml_chars(text: &str) -> Result<()> {
    if text.chars().any(|c| !matches!(c, '\u{9}' | '\u{A}' | '\u{D}' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')) {
        return Err(invalid("XML 包含非法字符"));
    }
    Ok(())
}

// XML 1.0 的 NCName：命名空间前缀和本地名里不能有冒号。
fn valid_ncname(name: &str) -> bool {
    fn start(c: char) -> bool {
        matches!(c, 'A'..='Z' | '_' | 'a'..='z' | '\u{C0}'..='\u{D6}' |
            '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}' |
            '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}' | '\u{2070}'..='\u{218F}' |
            '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' |
            '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
    }
    let mut chars = name.chars();
    chars.next().is_some_and(start)
        && chars.all(|c| {
            start(c)
                || matches!(c,
        '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
        })
}

// 把带前缀的名字解析成（命名空间, 本地名）。
//
// 按 XML 规范：没有前缀的属性不属于任何命名空间（默认命名空间对它不生效）；
// 没有前缀的元素属于当前声明的默认命名空间。`xml` 前缀固定指向标准地址，不需要声明。
fn expanded_name(
    name: &str,
    namespaces: &BTreeMap<String, String>,
    attribute: bool,
) -> Result<(Option<String>, String)> {
    if let Some((prefix, local)) = name.split_once(':') {
        if !valid_ncname(prefix) || !valid_ncname(local) || prefix == "xmlns" {
            return Err(invalid(format!("非法 XML 限定名: {name}")));
        }
        let namespace = if prefix == "xml" {
            "http://www.w3.org/XML/1998/namespace"
        } else {
            namespaces
                .get(&format!("xmlns:{prefix}"))
                .map(String::as_str)
                .filter(|ns| !ns.is_empty())
                .ok_or_else(|| invalid(format!("未声明的命名空间前缀: {prefix}")))?
        };
        Ok((Some(namespace.into()), local.into()))
    } else {
        if !valid_ncname(name) {
            return Err(invalid(format!("非法 XML 名称: {name}")));
        }
        let namespace = if attribute {
            None
        } else {
            namespaces.get("xmlns").filter(|ns| !ns.is_empty()).cloned()
        };
        Ok((namespace, name.into()))
    }
}

// 检查命名空间声明本身是否合法：`xml` 前缀只能绑定到标准地址，
// 保留的命名空间地址不能绑到别的名字上，带前缀的声明不能是空地址。
fn validate_namespace_binding(key: &str, value: &str) -> Result<()> {
    const XML: &str = "http://www.w3.org/XML/1998/namespace";
    const XMLNS: &str = "http://www.w3.org/2000/xmlns/";
    if key == "xmlns:xml" {
        if value != XML {
            return Err(invalid("xml 前缀必须绑定到标准 XML 命名空间"));
        }
    } else if value == XML || value == XMLNS {
        return Err(invalid("保留命名空间不能绑定到默认或其他前缀"));
    }
    if let Some(prefix) = key.strip_prefix("xmlns:") {
        if !valid_ncname(prefix) || prefix == "xmlns" || value.is_empty() {
            return Err(invalid(format!("非法 XML 命名空间声明: {key}")));
        }
    }
    Ok(())
}

// 把新节点挂到栈顶元素（当前打开的元素）下面。栈是空的说明它就是根元素；
// 已经有根元素又来一个，说明文档里有多个根，是错误。
fn append_node(stack: &mut [XmlNode], root: &mut Option<XmlNode>, node: XmlNode) -> Result<()> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(XmlPart::Element(node));
    } else if root.replace(node).is_some() {
        return Err(invalid("XML 只能有一个根元素"));
    }
    Ok(())
}

// 把实体（`&amp;`、`&#x41;` 这类）还原成字符。只还原实体，不改动空白：
// 属性值里的制表符和换行保持原样。
// `base` 是这段文本在它所在的文本块里的起始字节。报错里的位置按整个文本块算，要加上它。
fn unescape(raw: &str, base: usize) -> Result<String> {
    let text = quick_xml::escape::unescape(raw).map_err(|error| shift_escape_error(error, base))?;
    Ok(text.into_owned())
}

// quick-xml 报的位置是相对这次传进去的字符串的。这里传的只是文本块里的一段，补上它在文本块里的偏移。
fn shift_escape_error(error: EscapeError, base: usize) -> quick_xml::Error {
    let shift = |range: std::ops::Range<usize>| (range.start + base)..(range.end + base);
    match error {
        EscapeError::UnrecognizedEntity(range, name) => {
            EscapeError::UnrecognizedEntity(shift(range), name)
        }
        EscapeError::UnterminatedEntity(range) => EscapeError::UnterminatedEntity(shift(range)),
        other => other,
    }
    .into()
}

/// 把 XML 读成一棵节点树，并按选项限制输入大小、节点数量和嵌套深度。
///
/// 序列化（`to_xfdf_string`）也用它来复查自己的输出，
/// 所以手工构造的扩展属性或原始 XML 里要是混进了坏数据，会在返回给调用方之前被发现。
pub(super) fn read_xml(xml: &str, options: &XfdfParseOptions) -> Result<XmlNode> {
    if xml.len() > options.max_input_bytes {
        return Err(invalid(format!(
            "XML 超过输入字节限制 {}",
            options.max_input_bytes
        )));
    }
    check_xml_chars(xml)?;
    let mut reader = NsReader::from_str(xml);
    reader.config_mut().trim_text(false);
    reader.config_mut().check_comments = true;
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root = None;
    let mut node_count = 0usize;
    let mut saw_declaration = false;
    // 当前文本块里，这一条之前已经读过的字节数，只用来说明报错的位置。
    let mut text_run = 0usize;
    loop {
        let offset = reader.buffer_position();
        let event = reader.read_event()?;
        // 文本和实体引用连在一起算一个文本块；遇到标签、CDATA 这些就从头算。
        if !matches!(event, Event::Text(_) | Event::GeneralRef(_)) {
            text_run = 0;
        }
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                node_count += 1;
                if node_count > options.max_nodes || stack.len() + 1 > options.max_depth {
                    return Err(invalid("XML 节点数量或嵌套深度超过限制"));
                }
                let mut attrs = BTreeMap::new();
                let mut namespaces = stack
                    .last()
                    .map(|n| n.namespaces.clone())
                    .unwrap_or_default();
                for attr in element.attributes() {
                    let attr = attr.map_err(|error| invalid(format!("非法 XML 属性: {error}")))?;
                    let key = attr.key.as_ref().to_string();
                    if attr.value.contains('<') {
                        return Err(invalid("XML 属性值不能包含未转义的 <"));
                    }
                    let value = unescape(&attr.value, 0)?;
                    check_xml_chars(&value)?;
                    if key == "xmlns" || key.starts_with("xmlns:") {
                        validate_namespace_binding(&key, &value)?;
                        namespaces.insert(key.clone(), value.clone());
                    }
                    attrs.insert(key, value);
                }
                let mut expanded_attrs = BTreeSet::new();
                for key in attrs
                    .keys()
                    .filter(|key| key.as_str() != "xmlns" && !key.starts_with("xmlns:"))
                {
                    let expanded = expanded_name(key, &namespaces, true)?;
                    if !expanded_attrs.insert(expanded) {
                        return Err(invalid(format!("命名空间解析后重复的 XML 属性: {key}")));
                    }
                }
                let name = element.name().as_ref().to_string();
                let (namespace, local) = expanded_name(&name, &namespaces, false)?;
                let node = XmlNode {
                    name,
                    local,
                    namespace,
                    attrs,
                    namespaces,
                    children: Vec::new(),
                    offset,
                };
                if matches!(event, Event::Empty(_)) {
                    append_node(&mut stack, &mut root, node)?;
                } else {
                    stack.push(node);
                }
            }
            Event::End(_) => {
                let node = stack.pop().ok_or_else(|| invalid("不匹配的结束标签"))?;
                append_node(&mut stack, &mut root, node)?;
            }
            Event::Text(text) => {
                if text.contains("]]>") {
                    return Err(invalid("普通 XML 文本不能包含 ]]>"));
                }
                let raw_len = text.len();
                let text = unescape(&text, text_run)?;
                text_run += raw_len;
                check_xml_chars(&text)?;
                if let Some(node) = stack.last_mut() {
                    node.children.push(XmlPart::Text(text));
                } else if !text.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n')) {
                    return Err(invalid("根元素外出现文本"));
                }
            }
            Event::GeneralRef(reference) => {
                // quick-xml 把文本里的实体引用（`&amp;`、`&#x41;`）当成单独的事件，不夹在文本里。
                // 还原成字符，和前后的文本拼在一起。
                let raw_len = reference.len() + 2;
                let text = unescape(&format!("&{};", reference.as_ref()), text_run)?;
                text_run += raw_len;
                check_xml_chars(&text)?;
                if let Some(node) = stack.last_mut() {
                    node.children.push(XmlPart::Text(text));
                } else {
                    return Err(invalid("根元素外出现文本"));
                }
            }
            Event::CData(text) => {
                let text = text.into_inner().into_owned();
                if let Some(node) = stack.last_mut() {
                    node.children.push(XmlPart::Text(text));
                } else {
                    return Err(invalid("CDATA 必须位于根元素内"));
                }
            }
            Event::DocType(_) => return Err(invalid("不允许 DTD 或外部实体")),
            Event::Decl(declaration) => {
                if saw_declaration || offset != 0 || root.is_some() || !stack.is_empty() {
                    return Err(invalid("XML 声明只能在文档开头出现一次"));
                }
                saw_declaration = true;
                if declaration.version()?.as_ref() != "1.0" {
                    return Err(invalid("当前只支持 XML 1.0"));
                }
                if let Some(encoding) = declaration.encoding() {
                    // encoding 写错时 quick-xml 报的是 AttrError，转成 quick_xml::Error，归到 XmlParse。
                    let encoding = encoding.map_err(quick_xml::Error::from)?;
                    if !encoding.eq_ignore_ascii_case("UTF-8")
                        && !encoding.eq_ignore_ascii_case("UTF8")
                    {
                        return Err(invalid("字符串解析仅支持 UTF-8；请先将源文件转码为 UTF-8"));
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err(invalid("XML 文档未完整闭合"));
    }
    root.ok_or_else(|| invalid("XML 缺少根元素"))
}
