//! Throwaway GPUI route spike for map #81.
//!
//! Scope of this stage: prove the shell composes — a themed macOS window, the
//! title bar with its traffic-light inset, and a Dock with Primary / Editor /
//! Bottom regions — and produce the build and dev-loop numbers the route ADR
//! needs. Real `prisena-core` evidence arrives in the next ticket; the panels
//! here name where it will land and say so on their faces.

use gpui::{
    App, AppContext as _, Context, Entity, Focusable, FocusHandle, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Window, WindowOptions, div, px,
};
use gpui_component::{
    ActiveTheme as _, Root, Sizable as _, StyledExt as _, ThemeMode, TitleBar,
    button::{Button, ButtonVariants as _},
    dock::{DockArea, DockGeometry, DockItem, Panel, PanelEvent},
    theme::Theme,
};
use gpui_component_assets::Assets;
use std::sync::Arc;

const DOCK_ID: &str = "prisena-spike-dock";
const DOCK_VERSION: usize = 1;

/// One placeholder region of the workbench.
///
/// It carries the name of the production View that will occupy it so a
/// reviewer can read the layout as the real thing, and a one-line note about
/// what is not wired yet so the mock is never mistaken for evidence.
struct SpikePanel {
    name: &'static str,
    heading: SharedString,
    note: SharedString,
    focus_handle: FocusHandle,
}

impl SpikePanel {
    fn new(
        name: &'static str,
        heading: impl Into<SharedString>,
        note: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            name,
            heading: heading.into(),
            note: note.into(),
            focus_handle: cx.focus_handle(),
        }
    }

    fn entity(
        name: &'static str,
        heading: impl Into<SharedString>,
        note: impl Into<SharedString>,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| Self::new(name, heading, note, cx))
    }
}

impl Focusable for SpikePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl gpui::EventEmitter<PanelEvent> for SpikePanel {}

impl Panel for SpikePanel {
    fn panel_name(&self) -> &'static str {
        self.name
    }

    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.heading.clone()
    }
}

impl Render for SpikePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .v_flex()
            .size_full()
            .gap_2()
            .p_4()
            .text_sm()
            .child(div().font_semibold().child(self.heading.clone()))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.note.clone()),
            )
    }
}

struct Workbench {
    dock_area: Entity<DockArea>,
    focus_handle: FocusHandle,
}

impl Workbench {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // ADR-0030's floating-card grammar: an 8px gutter and 8px radius, so
        // the Explorer and each editor group read as cards on a backdrop.
        let dock_area = cx.new(|cx| {
            DockArea::new(DOCK_ID, Some(DOCK_VERSION), window, cx)
                .dock_geometry(DockGeometry::card(px(8.), px(8.)))
        });
        let weak = dock_area.downgrade();

        let center = DockItem::tabs(
            vec![Arc::new(SpikePanel::entity(
                "EditorGroup",
                "Editor group",
                "File and Run Tabs land here; today this only proves the region composes.",
                cx,
            ))],
            &weak,
            window,
            cx,
        );
        let primary = DockItem::tab(
            SpikePanel::entity(
                "Explorer",
                "Explorer",
                "A real prisena-core directory tree replaces this in the next ticket.",
                cx,
            ),
            &weak,
            window,
            cx,
        );
        let bottom = DockItem::tabs(
            vec![
                Arc::new(SpikePanel::entity(
                    "Evidence",
                    "Evidence",
                    "Parquet footer evidence from the kernel replaces this.",
                    cx,
                )),
                Arc::new(SpikePanel::entity(
                    "Results",
                    "Results",
                    "A bounded DataFusion result preview replaces this.",
                    cx,
                )),
            ],
            &weak,
            window,
            cx,
        );

        dock_area.update(cx, |area, cx| {
            area.set_center(center, window, cx);
            area.set_left_dock(primary, Some(px(300.)), true, window, cx);
            area.set_bottom_dock(bottom, Some(px(220.)), true, window, cx);
        });

        Self {
            dock_area,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Focusable for Workbench {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Workbench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.theme().mode.is_dark();

        div()
            .v_flex()
            .size_full()
            .child(
                TitleBar::new().child(
                    div()
                        .h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(div().text_sm().child("Prisena — GPUI route spike"))
                        .child(
                            Button::new("appearance")
                                .ghost()
                                .xsmall()
                                .label(if dark { "Light" } else { "Dark" })
                                .on_click(cx.listener(|_, _, window, cx| {
                                    let next = if cx.theme().mode.is_dark() {
                                        ThemeMode::Light
                                    } else {
                                        ThemeMode::Dark
                                    };
                                    Theme::change(next, Some(window), cx);
                                })),
                        ),
                ),
            )
            .child(div().flex_1().min_h(px(0.)).child(self.dock_area.clone()))
            .child(
                div()
                    .h_flex()
                    .h(px(22.))
                    .items_center()
                    .justify_between()
                    .px_2()
                    .text_xs()
                    .bg(cx.theme().title_bar)
                    .text_color(cx.theme().muted_foreground)
                    .child("No source opened")
                    .child("Throwaway spike · no evidence"),
            )
    }
}

fn main() {
    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            // DataFusion needs tokio; GPUI runs on smol. zed's bridge owns the
            // runtime as a Global and hops results back onto the GPUI
            // executor, so the kernel can stay unchanged.
            gpui_tokio::init(cx);
            cx.activate(true);

            cx.spawn(async move |cx| {
                cx.open_window(
                    WindowOptions {
                        titlebar: Some(TitleBar::title_bar_options()),
                        ..Default::default()
                    },
                    |window, cx| {
                        let workbench = cx.new(|cx| Workbench::new(window, cx));
                        cx.new(|cx| Root::new(workbench, window, cx))
                    },
                )
                .expect("spike window should open");
            })
            .detach();
        });
}
