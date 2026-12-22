//! TD-012: compile-time verification of the pinned `iced` API surface.

use std::time::Duration;

use iced::widget::{
    button, column, container, image, mouse_area, row, scrollable, space, stack, svg, text,
    text_input,
};
use iced::{Element, Subscription, Task, Theme};

fn boot() -> u8 {
    0
}

fn update(state: &mut u8, message: ()) {
    let _ = (state, message);
}

fn view(state: &u8) -> Element<'_, ()> {
    text(*state).into()
}

fn theme(_state: &u8) -> Theme {
    Theme::Light
}

#[test]
fn iced_0_14_application_and_widget_apis_compile() {
    let _application =
        iced::application(boot, update, view)
            .theme(theme)
            .window(iced::window::Settings {
                size: iced::Size::new(1024.0, 720.0),
                min_size: Some(iced::Size::new(480.0, 360.0)),
                ..Default::default()
            });

    let _task: Task<()> = Task::none();
    let _input: Element<'_, ()> = text_input("placeholder", "value").on_input(|_| ()).into();
    let _button: Element<'_, ()> = button(text("button")).on_press(()).into();
    let _layout: Element<'_, ()> = row![
        column![container(text("column")).padding(4)],
        scrollable(space().height(100)),
        mouse_area(text("area")),
    ]
    .spacing(4)
    .into();
    let _stack: Element<'_, ()> = stack([text("a").into(), text("b").into()]).into();
    let _image: Element<'_, ()> = image(image::Handle::from_bytes(vec![0u8; 4])).into();
    let _svg: Element<'_, ()> = svg(svg::Handle::from_memory(b"<svg/>".to_vec())).into();

    let _subscription: Subscription<()> =
        Subscription::batch([
            iced::time::every(Duration::from_millis(50)).map(|_| ()),
            iced::window::events().map(|(_, event)| match event {
                iced::window::Event::Resized(_)
                | iced::window::Event::FileDropped(_)
                | iced::window::Event::CloseRequested => (),
                _ => (),
            }),
            iced::keyboard::listen().map(|event| {
                if let iced::keyboard::Event::KeyPressed { .. } = event {}
            }),
            iced::system::theme_changes().map(|_| ()),
        ]);
}
