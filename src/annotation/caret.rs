//! 插入符。

use super::*;

/// 插入符标记的形状（XFDF 的 `symbol` 属性）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaretSymbol {
    /// 插入符（∧ 形），默认值；XFDF 里写 `symbol="None"`。
    #[default]
    None,
    /// 段落标记（¶ 形）；XFDF 里写 `symbol="P"`。
    P,
}

/// 插入符标记；不是编辑或删除页面正文的操作。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaretAnnotation {
    /// 公共字段（页码、位置、作者等），见 [`AnnotationBase`]。其中 `color` 是标记的颜色。
    #[serde(flatten)]
    pub base: AnnotationBase,
    /// 标记的形状，默认是插入符。
    #[serde(default)]
    pub symbol: CaretSymbol,
    /// PDF /RD：矩形四边与标记范围的差值，不是绝对坐标。
    #[serde(default)]
    pub fringe: Option<Rect>,
}
