//! Photo viewer state: zoom/pan, navigation within a media group, save/copy,
//! and close behavior.

use tgx_core::model::{MediaId, MessageId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewerItem {
    pub message_id: MessageId,
    pub media_id: MediaId,
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PhotoViewer {
    pub items: Vec<ViewerItem>,
    pub index: usize,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub fit: bool,
    pub copied: bool,
    pub saved: bool,
}

pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 8.0;

impl Default for PhotoViewer {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            index: 0,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            fit: true,
            copied: false,
            saved: false,
        }
    }
}

impl PhotoViewer {
    pub fn open(items: Vec<ViewerItem>, index: usize) -> Self {
        let index = if items.is_empty() {
            0
        } else {
            index.min(items.len() - 1)
        };
        Self {
            items,
            index,
            ..Self::default()
        }
    }

    pub fn is_open(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn current(&self) -> Option<&ViewerItem> {
        self.items.get(self.index)
    }

    pub fn has_next(&self) -> bool {
        self.index + 1 < self.items.len()
    }

    pub fn has_previous(&self) -> bool {
        self.index > 0
    }

    pub fn next_item(&mut self) -> bool {
        if !self.has_next() {
            return false;
        }
        self.index += 1;
        self.reset_view();
        true
    }

    pub fn previous(&mut self) -> bool {
        if !self.has_previous() {
            return false;
        }
        self.index -= 1;
        self.reset_view();
        true
    }

    pub fn zoom_in(&mut self) -> f32 {
        self.zoom = (self.zoom * 1.25).clamp(MIN_ZOOM, MAX_ZOOM);
        self.fit = false;
        self.zoom
    }

    pub fn zoom_out(&mut self) -> f32 {
        self.zoom = (self.zoom / 1.25).clamp(MIN_ZOOM, MAX_ZOOM);
        self.fit = false;
        self.zoom
    }

    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.fit = true;
        self.copied = false;
        self.saved = false;
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        self.pan_x = (self.pan_x + dx).clamp(-10_000.0, 10_000.0);
        self.pan_y = (self.pan_y + dy).clamp(-10_000.0, 10_000.0);
        self.fit = false;
    }

    pub fn mark_copied(&mut self) {
        self.copied = true;
    }

    pub fn mark_saved(&mut self) {
        self.saved = true;
    }

    pub fn set_downloaded_path(&mut self, path: impl Into<String>) -> bool {
        let Some(item) = self.items.get_mut(self.index) else {
            return false;
        };
        item.path = Some(path.into());
        true
    }

    pub fn can_save(&self) -> bool {
        self.current().and_then(|item| item.path.as_ref()).is_some()
    }

    pub fn save_path(&self) -> Option<&str> {
        self.current()
            .and_then(|item| item.path.as_deref())
            .filter(|path| !path.is_empty())
    }

    pub fn close(&mut self) {
        self.items.clear();
        self.index = 0;
        self.reset_view();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: i32) -> ViewerItem {
        ViewerItem {
            message_id: MessageId(id),
            media_id: MediaId(format!("m{id}")),
            path: None,
        }
    }

    #[test]
    fn viewer_navigates_zooms_pans_saves_and_closes() {
        let mut viewer = PhotoViewer::open(vec![item(1), item(2), item(3)], 1);
        assert_eq!(viewer.current().unwrap().message_id, MessageId(2));
        assert!(viewer.has_previous() && viewer.has_next());
        assert!(viewer.next_item());
        assert_eq!(viewer.current().unwrap().message_id, MessageId(3));
        assert!(!viewer.next_item());
        assert!(viewer.previous());
        assert_eq!(viewer.current().unwrap().message_id, MessageId(2));
        viewer.zoom_in();
        assert!(viewer.zoom > 1.0);
        viewer.pan_by(10.0, -5.0);
        assert_eq!((viewer.pan_x, viewer.pan_y), (10.0, -5.0));
        viewer.zoom_out();
        assert!(viewer.zoom < 1.25);
        viewer.reset_view();
        assert_eq!(viewer.zoom, 1.0);
        assert!(viewer.fit);
        assert!(!viewer.can_save());
        assert!(viewer.set_downloaded_path("/tmp/photo.jpg"));
        assert!(viewer.can_save());
        viewer.mark_saved();
        assert!(viewer.saved);
        viewer.mark_copied();
        assert!(viewer.copied);
        viewer.close();
        assert!(!viewer.is_open());
    }
}
