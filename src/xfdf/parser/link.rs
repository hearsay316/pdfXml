//! 链接注释的目标：`uri`、`dest` 属性，`Dest` 和 `OnActivation` 子元素。
//!
//! 页内跳转的页码基数见 [`LinkPageNumbering`]。

use super::*;

// 解析链接的 `highlight` 属性，接受完整写法和单字母缩写。没写时按阅读器的默认行为取反色（Invert）。
pub(in crate::xfdf) fn highlight_mode(value: Option<&str>) -> Result<LinkHighlightMode> {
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
pub(super) fn link_target(
    node: &XmlNode,
    options: &XfdfParseOptions,
) -> Result<Option<LinkTarget>> {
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
