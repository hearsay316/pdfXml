//! 有上限的 XML 解析和 XFDF 结构校验。不加载外部实体，也不访问任何外部资源。
use super::*;
use quick_xml::escape::EscapeError;
use quick_xml::events::Event;
use quick_xml::NsReader;
use std::collections::{BTreeMap, BTreeSet};

/// 解析出来的一个 XML 元素。
#[derive(Debug)]
pub(super) struct XmlNode {
    /// 源文件里写出来的名字，带前缀，例如 `pdf:custom`。
    name: String,
    /// 去掉前缀后的本地名，例如 `highlight`。XFDF 的结构判断都用它。
    local: String,
    /// 解析后的命名空间地址；元素没有前缀、也没声明默认命名空间时是 `None`。
    namespace: Option<String>,
    /// 属性，键是源文件里的写法（带前缀，例如 `xml:space`）。按名字排序，所以输出稳定。
    attrs: BTreeMap<String, String>,
    /// 这个元素的作用域里生效的命名空间声明（含从祖先继承的）。
    namespaces: BTreeMap<String, String>,
    /// 子节点，保持文档顺序：文本和子元素交错。
    children: Vec<XmlPart>,
    /// 元素起始标签在输入里的字节偏移，诊断里的 `byte_offset` 取自这里。
    offset: u64,
}

/// 元素的孩子：要么是子元素，要么是一段文本。
#[derive(Debug)]
enum XmlPart {
    Element(XmlNode),
    Text(String),
}

impl XmlNode {
    fn elements(&self) -> impl Iterator<Item = &XmlNode> {
        self.children.iter().filter_map(|part| match part {
            XmlPart::Element(node) => Some(node),
            _ => None,
        })
    }

    fn text(&self) -> String {
        let mut output = String::new();
        for child in &self.children {
            match child {
                XmlPart::Text(text) => output.push_str(text),
                XmlPart::Element(node) => output.push_str(&node.text()),
            }
        }
        output
    }

    fn direct_text(&self) -> String {
        self.children
            .iter()
            .filter_map(|part| match part {
                XmlPart::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    fn xml(&self) -> String {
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

    fn inner_xml(&self) -> String {
        self.children
            .iter()
            .map(|part| match part {
                XmlPart::Text(text) => escape_xml_text(text),
                XmlPart::Element(node) => node.xml(),
            })
            .collect()
    }
}

fn invalid(message: impl Into<String>) -> PdfXmlError {
    PdfXmlError::InvalidXfdfFormat(message.into())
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
pub(super) fn decode_escaped_text(text: &str) -> Option<String> {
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

// 一次解析过程里累积的状态。
struct Context<'a> {
    options: &'a XfdfParseOptions,
    // 到目前为止的诊断，按出现的先后排列。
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

    // 记录一条诊断。只有 PreservedExtension 是 Info 级，其余都是 Warning；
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

    fn fields(&mut self, node: &XmlNode, output: &mut Vec<XfdfField>) -> Result<()> {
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

    fn field(&mut self, node: &XmlNode) -> Result<XfdfField> {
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

    fn validate_attrs(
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
            if !XfdfDocument::is_known_attr(&node.local, key) {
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
            if !XfdfDocument::is_known_attr(&node.local, standard) {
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
            if XfdfDocument::is_known_attr(&node.local, key) {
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

    // 解析一条注释。`node` 是注释元素；弹窗会带 `parent`，里面是父注释的名字和属性。
    //
    // 能建的交给 XfdfDocument::build_annotation；建不起来的（属性矛盾、链接目标不合法……）
    // 不让整个文件失败，而是记一条诊断，把原始 XML 放进 unsupported_annotations，XFDF 往返时不丢。
    fn annotation(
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
            || !XfdfDocument::is_annotation_tag(&node.local)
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
        let built = XfdfDocument::build_annotation_with_children(&node.local, &attrs, &contents)
            .and_then(|mut annotation| {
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

// 解析注释的 `flags` 属性，返回 PDF 的标志位。支持三种写法：
// 逗号或空白分隔的名字（`print,nozoom`，不分大小写）、带 `0x` 的十六进制、
// 以及不带前缀的十六进制（旧版本写出的格式）。空串等价于 0。有不认识的名字就返回 `None`。
pub(super) fn parse_flags(value: &str) -> Option<u32> {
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
pub(super) fn flags_string(flags: u32) -> String {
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
pub(super) fn parse_dashes(value: &str) -> Option<Vec<f32>> {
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

fn valid_numbers(value: &str, group: usize, multiple: bool) -> bool {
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

// 解析链接的 `highlight` 属性，接受完整写法和单字母缩写。没写时按阅读器的默认行为取反色（Invert）。
pub(super) fn highlight_mode(value: Option<&str>) -> Result<LinkHighlightMode> {
    Ok(match value.unwrap_or("Invert") {
        "None" | "N" => LinkHighlightMode::None,
        "Invert" | "I" => LinkHighlightMode::Invert,
        "Outline" | "O" => LinkHighlightMode::Outline,
        "Push" | "P" => LinkHighlightMode::Push,
        other => return Err(invalid(format!("无效 Link highlight: {other}"))),
    })
}

// 要求元素恰好有一个子元素，并且和它同命名空间；结构对不上就报错，不猜。
fn only_child<'a>(node: &'a XmlNode, namespace: Option<&str>) -> Result<&'a XmlNode> {
    let children = node.elements().collect::<Vec<_>>();
    if children.len() != 1 || children[0].namespace.as_deref() != namespace {
        return Err(invalid(format!(
            "{} 必须包含一个同命名空间的目标元素",
            node.local
        )));
    }
    Ok(children[0])
}

// 解析 `<Dest>` 里的目的地：`<Named Name="..."/>` 是命名目的地；
// 其余是 `<模式 Page="N" …/>`，模式（XYZ、Fit、FitH……）决定后面有几个参数。
// WebViewer 对“沿用阅读器当前值”的参数写空串，这里和没写同样处理成 `None`。
fn destination(node: &XmlNode, options: &XfdfParseOptions) -> Result<LinkTarget> {
    let child = only_child(node, node.namespace.as_deref())?;
    if child.local == "Named" {
        let name = child
            .attrs
            .get("Name")
            .ok_or_else(|| invalid("Named 缺少 Name"))?
            .clone();
        return Ok(LinkTarget::Named { name });
    }
    let mode = LinkDestinationMode::from_name(&child.local)
        .ok_or_else(|| invalid("不支持的 Link 目的地显示方式"))?;
    let page = child
        .attrs
        .get("Page")
        .ok_or_else(|| invalid("Link 目的地缺少 Page"))?
        .trim()
        .parse::<usize>()
        .map_err(|_| invalid("无效 Link Page"))?;
    // `Page` 的页码基数由调用方决定：默认从 1 起算（WebViewer），可选历史的从 0 起算。
    let page = options
        .link_page_numbering
        .page_to_index(page)
        .ok_or_else(|| invalid("Link 目的地的 Page 小于 1（页码从 1 起算）"))?;
    if page > options.max_page_index {
        return Err(invalid("Link 目标页码超过限制"));
    }
    let mut parameters = Vec::new();
    for name in mode.parameter_names() {
        // WebViewer 对沿用阅读器当前值的参数写空串或 NaN，都等价于 null。
        let parameter = match child.attrs.get(*name).map(|value| value.trim()) {
            Some(value) if !value.is_empty() && value != "null" => {
                let n = value
                    .parse::<f64>()
                    .map_err(|_| invalid(format!("无效目的地参数 {name}")))?;
                // NaN 表示这个参数没定下来（WebViewer 会写 Zoom="NaN"），和空串一样不写进目的地。
                // 无穷大和超出单精度范围的数照旧报错。
                if n.is_nan() {
                    None
                } else if !n.is_finite() || !(n as f32).is_finite() {
                    return Err(invalid("目的地参数必须为可表示的有限数"));
                } else {
                    Some(n)
                }
            }
            _ => None,
        };
        if mode == LinkDestinationMode::FitR && parameter.is_none() {
            return Err(invalid("FitR 必须具有四个矩形参数"));
        }
        parameters.push(parameter);
    }
    Ok(LinkTarget::Page {
        page,
        view: LinkDestinationView { mode, parameters },
    })
}

// 找出链接的目标。XFDF 里写目标的方式有四种：`uri` 属性、`dest` 属性、`<Dest>` 子元素、
// 以及包着动作的 `<OnActivation>` 子元素。声明了多个就报错，不替调用方挑一个。
fn link_target(node: &XmlNode, options: &XfdfParseOptions) -> Result<Option<LinkTarget>> {
    let candidates = node
        .elements()
        .filter(|n| {
            n.namespace == node.namespace && matches!(n.local.as_str(), "Dest" | "OnActivation")
        })
        .collect::<Vec<_>>();
    let simple_count =
        usize::from(node.attrs.contains_key("uri")) + usize::from(node.attrs.contains_key("dest"));
    if candidates.len() + simple_count > 1 {
        return Err(invalid("Link 同时声明了多个目标"));
    }
    if let Some(uri) = node.attrs.get("uri") {
        return Ok(Some(LinkTarget::Uri {
            uri: uri.clone(),
            is_map: false,
        }));
    }
    if let Some(name) = node.attrs.get("dest") {
        return Ok(Some(LinkTarget::Named { name: name.clone() }));
    }
    let Some(target) = candidates.first() else {
        return Ok(None);
    };
    if target.local == "Dest" {
        return destination(target, options).map(Some);
    }
    let action = only_child(target, target.namespace.as_deref())?;
    if action.local != "Action" {
        return Err(invalid("OnActivation 缺少 Action"));
    }
    let child = only_child(action, action.namespace.as_deref())?;
    match child.local.as_str() {
        "URI" => {
            let uri = child
                .attrs
                .get("Name")
                .ok_or_else(|| invalid("URI 缺少 Name"))?
                .clone();
            let is_map = match child
                .attrs
                .get("IsMap")
                .map(String::as_str)
                .unwrap_or("false")
            {
                "true" | "yes" | "1" => true,
                "false" | "no" | "0" => false,
                _ => return Err(invalid("无效 URI IsMap")),
            };
            Ok(Some(LinkTarget::Uri { uri, is_map }))
        }
        "GoTo" => {
            let dest = only_child(child, child.namespace.as_deref())?;
            if dest.local != "Dest" {
                return Err(invalid("GoTo 缺少 Dest"));
            }
            destination(dest, options).map(Some)
        }
        other => Err(invalid(format!(
            "不支持 Link 动作 {other}；不会执行脚本或 Launch/远程动作"
        ))),
    }
}
