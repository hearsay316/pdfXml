//! 顶栏：应用的名字，和切换深浅色的按钮。

use crate::state::PdfXmlGuiApp;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable, StyledExt, ThemeMode};
use gpui_kit::{div, px, Context, IntoElement, ParentElement, Styled};

pub(super) fn header(cx: &mut Context<PdfXmlGuiApp>) -> impl IntoElement {
    let theme = cx.theme().clone();
    let is_dark = matches!(theme.mode, ThemeMode::Dark);

    div()
        .h(px(64.))
        .px_6()
        .flex_none()
        .h_flex()
        .items_center()
        .justify_between()
        .bg(theme.background)
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .size(px(36.))
                        .rounded_lg()
                        .bg(theme.primary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Icon::new(IconName::FileText)
                                .small()
                                .text_color(theme.primary_foreground),
                        ),
                )
                .child(
                    div()
                        .v_flex()
                        .gap_1()
                        .child(
                            Label::new("PDF 批注转换")
                                .text_base()
                                .font_semibold()
                                .text_color(theme.foreground),
                        )
                        .child(
                            Label::new("XFDF 与 PDF 批注双向转换")
                                .text_xs()
                                .text_color(theme.muted_foreground),
                        ),
                ),
        )
        .child(
            Button::new("theme-toggle")
                .ghost()
                .icon(if is_dark {
                    IconName::Sun
                } else {
                    IconName::Moon
                })
                .tooltip(if is_dark {
                    "切换到浅色"
                } else {
                    "切换到深色"
                })
                .on_click(cx.listener(|this, _, window, cx| this.toggle_theme(window, cx))),
        )
}
