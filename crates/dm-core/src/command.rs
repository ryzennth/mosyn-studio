use crate::error::CoreError;
use crate::scene::{
    ElementId, GroupMode, Scene, SceneElement, SceneElementType,
};

/// Atomic reversible edit command operating on a [`Scene`].
pub trait Command: Send + Sync {
    fn label(&self) -> &str;
    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError>;
    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError>;
}

/// Multi-level undo/redo stack with dirty-state tracking.
pub struct UndoStack {
    undo_stack: Vec<Box<dyn Command>>,
    redo_stack: Vec<Box<dyn Command>>,
    max_depth: usize,
    saved_cursor: usize,
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new(200)
    }
}

impl UndoStack {
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_depth: max_depth.max(1),
            saved_cursor: 0,
        }
    }

    pub fn execute(
        &mut self,
        scene: &mut Scene,
        mut cmd: Box<dyn Command>,
    ) -> Result<(), CoreError> {
        cmd.apply(scene)?;
        self.redo_stack.clear();
        self.undo_stack.push(cmd);
        if self.undo_stack.len() > self.max_depth {
            self.undo_stack.remove(0);
            self.saved_cursor = self.saved_cursor.saturating_sub(1);
        }
        Ok(())
    }

    pub fn undo(&mut self, scene: &mut Scene) -> Result<bool, CoreError> {
        let Some(mut cmd) = self.undo_stack.pop() else {
            return Ok(false);
        };
        cmd.undo(scene)?;
        self.redo_stack.push(cmd);
        Ok(true)
    }

    pub fn redo(&mut self, scene: &mut Scene) -> Result<bool, CoreError> {
        let Some(mut cmd) = self.redo_stack.pop() else {
            return Ok(false);
        };
        cmd.apply(scene)?;
        self.undo_stack.push(cmd);
        Ok(true)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn is_dirty(&self) -> bool {
        self.undo_stack.len() != self.saved_cursor
    }

    pub fn mark_saved(&mut self) {
        self.saved_cursor = self.undo_stack.len();
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.saved_cursor = 0;
    }
}

/// Inserts a new element into the scene at `index` (or appends when `None`).
pub struct AddElementCommand {
    element: SceneElement,
    index: Option<usize>,
}

impl AddElementCommand {
    pub fn new(element: SceneElement, index: Option<usize>) -> Self {
        Self { element, index }
    }
}

impl Command for AddElementCommand {
    fn label(&self) -> &str {
        "Add Element"
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let idx = self.index.unwrap_or(scene.elements.len()).min(scene.elements.len());
        self.index = Some(idx);
        scene.elements.insert(idx, self.element.clone());
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let pos = scene
            .index_of(self.element.id)
            .ok_or(CoreError::ElementNotFound(self.element.id))?;
        scene.elements.remove(pos);
        Ok(())
    }
}

/// Removes an element by ID and restores it at its original index on undo.
pub struct RemoveElementCommand {
    id: ElementId,
    removed: Option<(usize, SceneElement)>,
}

impl RemoveElementCommand {
    pub fn new(id: ElementId) -> Self {
        Self { id, removed: None }
    }
}

impl Command for RemoveElementCommand {
    fn label(&self) -> &str {
        "Remove Element"
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let pos = scene
            .index_of(self.id)
            .ok_or(CoreError::ElementNotFound(self.id))?;
        let el = scene.elements.remove(pos);
        self.removed = Some((pos, el));
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let (pos, el) = self
            .removed
            .take()
            .ok_or(CoreError::ElementNotFound(self.id))?;
        let idx = pos.min(scene.elements.len());
        scene.elements.insert(idx, el);
        Ok(())
    }
}

/// Reorders a layer inside `scene.elements`.
pub struct ReorderElementCommand {
    from: usize,
    to: usize,
}

impl ReorderElementCommand {
    pub fn new(from: usize, to: usize) -> Self {
        Self { from, to }
    }
}

impl Command for ReorderElementCommand {
    fn label(&self) -> &str {
        "Reorder Element"
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        scene.reorder_element(self.from, self.to)
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        scene.reorder_element(self.to, self.from)
    }
}

/// Updates layer parenting with cycle validation.
pub struct SetParentCommand {
    child: ElementId,
    new_parent: Option<ElementId>,
    old_parent: Option<ElementId>,
}

impl SetParentCommand {
    pub fn new(child: ElementId, new_parent: Option<ElementId>) -> Self {
        Self {
            child,
            new_parent,
            old_parent: None,
        }
    }
}

impl Command for SetParentCommand {
    fn label(&self) -> &str {
        "Set Parent"
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let old = scene
            .element(self.child)
            .ok_or(CoreError::ElementNotFound(self.child))?
            .parent;
        scene.set_parent(self.child, self.new_parent)?;
        self.old_parent = old;
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        scene.set_parent(self.child, self.old_parent)
    }
}

/// Inserts multiple elements atomically (e.g. multi-layer duplicate).
pub struct BatchAddCommand {
    items: Vec<(usize, SceneElement)>,
    label: &'static str,
}

impl BatchAddCommand {
    pub fn new(label: &'static str, items: Vec<(usize, SceneElement)>) -> Self {
        Self { items, label }
    }
}

impl Command for BatchAddCommand {
    fn label(&self) -> &str {
        self.label
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let mut ordered = self.items.clone();
        ordered.sort_by_key(|(idx, _)| *idx);
        for (idx, el) in ordered {
            let pos = idx.min(scene.elements.len());
            scene.elements.insert(pos, el);
        }
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        for (_, el) in self.items.iter().rev() {
            if let Some(pos) = scene.index_of(el.id) {
                scene.elements.remove(pos);
            }
        }
        Ok(())
    }
}

/// Removes multiple elements atomically and restores them at their exact original indices on undo.
pub struct BatchRemoveCommand {
    ids: Vec<ElementId>,
    removed: Vec<(usize, SceneElement)>,
    label: &'static str,
}

impl BatchRemoveCommand {
    pub fn new(label: &'static str, ids: Vec<ElementId>) -> Self {
        Self {
            ids,
            removed: Vec::new(),
            label,
        }
    }
}

impl Command for BatchRemoveCommand {
    fn label(&self) -> &str {
        self.label
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        self.removed.clear();
        let mut to_remove: Vec<usize> = self
            .ids
            .iter()
            .filter_map(|id| scene.index_of(*id))
            .collect();
        to_remove.sort_unstable();
        to_remove.dedup();
        // Remove from highest index downward so lower indices remain valid.
        for idx in to_remove.into_iter().rev() {
            let el = scene.elements.remove(idx);
            self.removed.push((idx, el));
        }
        self.removed.sort_by_key(|(idx, _)| *idx);
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        for (idx, el) in &self.removed {
            let pos = (*idx).min(scene.elements.len());
            scene.elements.insert(pos, el.clone());
        }
        Ok(())
    }
}

/// Atomically replaces multiple elements (e.g. moving a multi-selection on the canvas).
pub struct BatchReplaceCommand {
    label: &'static str,
    edits: Vec<(SceneElement, SceneElement)>,
}

impl BatchReplaceCommand {
    pub fn new(label: &'static str, edits: Vec<(SceneElement, SceneElement)>) -> Self {
        Self { label, edits }
    }
}

impl Command for BatchReplaceCommand {
    fn label(&self) -> &str {
        self.label
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        for (_, after) in &self.edits {
            let el = scene
                .element_mut(after.id)
                .ok_or(CoreError::ElementNotFound(after.id))?;
            *el = after.clone();
        }
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        for (before, _) in &self.edits {
            let el = scene
                .element_mut(before.id)
                .ok_or(CoreError::ElementNotFound(before.id))?;
            *el = before.clone();
        }
        Ok(())
    }
}

/// Wraps two or more selected elements into a nested `SceneElementType::Scene` group
/// (`Normal`, `Mask`, or `Exclude`) preserving exact visual position, timing, and Z-order.
pub struct GroupElementsCommand {
    ids: Vec<ElementId>,
    group_id: ElementId,
    mode: GroupMode,
    group_label: String,
    insert_idx: usize,
    removed: Vec<(usize, SceneElement)>,
}

impl GroupElementsCommand {
    pub fn new(
        ids: Vec<ElementId>,
        group_id: ElementId,
        mode: GroupMode,
        group_label: impl Into<String>,
    ) -> Self {
        Self {
            ids,
            group_id,
            mode,
            group_label: group_label.into(),
            insert_idx: 0,
            removed: Vec::new(),
        }
    }

    pub fn group_id(&self) -> ElementId {
        self.group_id
    }
}

impl Command for GroupElementsCommand {
    fn label(&self) -> &str {
        match self.mode {
            GroupMode::Normal => "Group Layers",
            GroupMode::Mask => "Mask Group",
            GroupMode::Exclude => "Exclude Group",
        }
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let mut indices: Vec<usize> = self
            .ids
            .iter()
            .filter_map(|id| scene.index_of(*id))
            .collect();
        indices.sort_unstable();
        indices.dedup();
        if indices.is_empty() {
            return Err(CoreError::ElementNotFound(self.group_id));
        }

        self.insert_idx = indices[0];
        self.removed.clear();
        for &idx in indices.iter().rev() {
            let el = scene.elements.remove(idx);
            self.removed.push((idx, el));
        }
        // Keep exact Z-order (`0` = top/frontmost).
        self.removed.sort_by_key(|(idx, _)| *idx);

        let group_start = self
            .removed
            .iter()
            .map(|(_, e)| e.start_time_ms)
            .min()
            .unwrap_or(0);
        let group_end = self
            .removed
            .iter()
            .map(|(_, e)| e.end_time_ms)
            .max()
            .unwrap_or(group_start + 100);
        let group_dur = (group_end - group_start).max(100);

        let mut children: Vec<SceneElement> = self
            .removed
            .iter()
            .map(|(_, e)| {
                let mut child = e.clone();
                child.start_time_ms -= group_start;
                child.end_time_ms -= group_start;
                child.in_time_ms -= group_start;
                child.out_time_ms -= group_start;
                child
            })
            .collect();

        // Clear parent refs that pointed outside the grouped selection so children stay anchored.
        let child_ids: Vec<ElementId> = children.iter().map(|c| c.id).collect();
        for c in &mut children {
            if let Some(pid) = c.parent {
                if !child_ids.contains(&pid) {
                    c.parent = None;
                }
            }
        }

        let mut nested = Scene::new(
            self.group_label.clone(),
            scene.width,
            scene.height,
            scene.frames_per_hundred_seconds,
            group_dur,
        );
        nested.background = crate::math::Color::TRANSPARENT;
        nested.auto_duration = false;
        nested.elements = children;

        let mut group_el = SceneElement::new(
            self.group_id,
            self.group_label.clone(),
            SceneElementType::Scene,
        );
        group_el.start_time_ms = group_start;
        group_el.end_time_ms = group_start + group_dur;
        group_el.in_time_ms = group_start;
        group_el.out_time_ms = group_start + group_dur;
        group_el.group_mode = self.mode;
        group_el.nested_scene = Some(Box::new(nested));

        let pos = self.insert_idx.min(scene.elements.len());
        scene.elements.insert(pos, group_el);
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        if let Some(pos) = scene.index_of(self.group_id) {
            scene.elements.remove(pos);
        }
        for (idx, el) in &self.removed {
            let pos = (*idx).min(scene.elements.len());
            scene.elements.insert(pos, el.clone());
        }
        Ok(())
    }
}

/// Dissolves a nested `SceneElementType::Scene` group back into the parent scene,
/// preserving exact visual position, timing offset, and Z-order.
pub struct UngroupElementCommand {
    group_id: ElementId,
    group_idx: usize,
    saved_group: Option<SceneElement>,
    child_ids: Vec<ElementId>,
}

impl UngroupElementCommand {
    pub fn new(group_id: ElementId) -> Self {
        Self {
            group_id,
            group_idx: 0,
            saved_group: None,
            child_ids: Vec::new(),
        }
    }

    pub fn restored_child_ids(&self) -> &[ElementId] {
        &self.child_ids
    }
}

impl Command for UngroupElementCommand {
    fn label(&self) -> &str {
        "Ungroup"
    }

    fn apply(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let pos = scene
            .index_of(self.group_id)
            .ok_or(CoreError::ElementNotFound(self.group_id))?;
        let group_el = scene.elements.remove(pos);
        self.group_idx = pos;

        let Some(nested) = group_el.nested_scene.clone() else {
            scene.elements.insert(pos, group_el);
            return Err(CoreError::InvalidOperation(
                "element is not a group with nested scene".to_string(),
            ));
        };

        let offset_t = group_el.start_time_ms;
        let group_loc = group_el.transform.location.value;
        let group_opacity = group_el.transform.opacity.value;
        let mut next_id = scene.next_element_id();
        self.child_ids.clear();

        let mut restored = Vec::with_capacity(nested.elements.len());
        for mut child in nested.elements {
            // Avoid ID collisions if another layer already uses the same ID.
            if scene.element(child.id).is_some() || restored.iter().any(|e: &SceneElement| e.id == child.id) {
                child.id = next_id;
                next_id += 1;
            }
            child.start_time_ms += offset_t;
            child.end_time_ms += offset_t;
            child.in_time_ms += offset_t;
            child.out_time_ms += offset_t;
            if !child.transform.location.is_animated() {
                child.transform.location.value.x += group_loc.x;
                child.transform.location.value.y += group_loc.y;
                child.transform.location.value.z += group_loc.z;
            } else {
                for kf in &mut child.transform.location.keyframes {
                    kf.value.x += group_loc.x;
                    kf.value.y += group_loc.y;
                    kf.value.z += group_loc.z;
                }
            }
            child.transform.opacity.value = (child.transform.opacity.value * group_opacity).clamp(0.0, 1.0);
            self.child_ids.push(child.id);
            restored.push(child);
        }

        for (i, child) in restored.into_iter().enumerate() {
            let insert_at = (pos + i).min(scene.elements.len());
            scene.elements.insert(insert_at, child);
        }
        self.saved_group = Some(group_el);
        Ok(())
    }

    fn undo(&mut self, scene: &mut Scene) -> Result<(), CoreError> {
        let Some(group_el) = self.saved_group.take() else {
            return Err(CoreError::ElementNotFound(self.group_id));
        };
        for cid in &self.child_ids {
            if let Some(p) = scene.index_of(*cid) {
                scene.elements.remove(p);
            }
        }
        let pos = self.group_idx.min(scene.elements.len());
        scene.elements.insert(pos, group_el);
        Ok(())
    }
}
