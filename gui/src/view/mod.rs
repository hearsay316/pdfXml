//! 窗口的内容。`render` 只负责把几个区块拼起来：顶栏、“转换设置”、状态条、“批注概览”。

mod header;
mod preview;
mod settings;

use crate::state::PdfXmlGuiApp;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme, Icon, IconName, Sizable, StyledExt, Theme};
use gpui_kit::{
    div, px, ClickEvent, Context, Entity, IntoElement, ParentElement, Render, Styled, Window,
};

impl Render for PdfXmlGuiApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();

        let left_column = div()
            .v_flex()
            .gap_4()
            .flex_1()
            .min_w(px(0.))
            .child(settings::card(self, &theme, cx))
            .child(status_bar(self, &theme));

        let body = div().flex_1().min_h(px(0.)).bg(theme.muted).child(
            div()
                .h_flex()
                .items_stretch()
                .gap_5()
                .size_full()
                .max_w(px(1200.))
                .mx_auto()
                .p_5()
                .child(left_column)
                .child(preview::card(&self.overview, &theme)),
        );

        div()
            .size_full()
            .v_flex()
            .bg(theme.background)
            .child(header::header(cx))
            .child(div().h(px(1.)).flex_none().bg(theme.border))
            .child(body)
    }
}

// 状态条：出了错显示错误，否则显示最近一条成功的消息。
fn status_bar(app: &PdfXmlGuiApp, theme: &Theme) -> impl IntoElement {
    let status_text = app
        .error_message
        .clone()
        .unwrap_or_else(|| app.status_message.clone());
    let (status_icon, status_color) = if app.error_message.is_some() {
        (IconName::CircleAlert, theme.danger)
    } else {
        (IconName::CircleCheck, theme.success)
    };

    div()
        .h_flex()
        .items_start()
        .gap_2()
        .p_3()
        .rounded_md()
        .bg(status_color.opacity(0.08))
        .border_1()
        .border_color(status_color.opacity(0.25))
        .child(Icon::new(status_icon).xsmall().text_color(status_color))
        .child(
            Label::new(status_text)
                .text_sm()
                .text_color(status_color)
                .flex_1()
                .min_w(px(0.)),
        )
}

// 一行“选文件”：上面是说明，下面是输入框和“浏览”按钮。
fn file_field(
    theme: &Theme,
    title: &'static str,
    icon: IconName,
    entity: &Entity<InputState>,
    browse_id: &'static str,
    action: fn(&mut PdfXmlGuiApp, &mut Window, &mut Context<PdfXmlGuiApp>),
    cx: &mut Context<PdfXmlGuiApp>,
) -> impl IntoElement {
    div()
        .v_flex()
        .gap_2()
        .child(
            div()
                .h_flex()
                .items_center()
                .gap_1()
                .child(Icon::new(icon).xsmall().text_color(theme.muted_foreground))
                .child(
                    Label::new(title)
                        .text_xs()
                        .font_medium()
                        .text_color(theme.muted_foreground),
                ),
        )
        .child(
            div()
                .h_flex()
                .gap_2()
                .child(Input::new(entity).flex_1())
                .child(
                    Button::new(browse_id)
                        .small()
                        .outline()
                        .icon(IconName::FolderOpen)
                        .tooltip("浏览文件")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            action(this, window, cx)
                        })),
                ),
        )
}
