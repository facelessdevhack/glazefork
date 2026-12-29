use anyhow::Context;
use wm_common::WindowState;

use crate::{
  animations::AnimationKind,
  commands::container::{
    detach_container, flatten_child_split_containers,
  },
  models::WindowContainer,
  traits::{CommonGetters, WindowGetters},
  wm_state::WmState,
};

#[allow(clippy::needless_pass_by_value)]
pub fn ignore_window(
  window: WindowContainer,
  state: &mut WmState,
) -> anyhow::Result<()> {
  // Create iterator of parent, grandparent, and great-grandparent.
  let ancestors = window.ancestors().take(3).collect::<Vec<_>>();

  // Stop any running animations before ignoring so they can't re-apply
  // effects (such as transparency) or reposition an ignored window.
  state
    .animations
    .cancel(window.native().id(), AnimationKind::Focus);
  state
    .animations
    .cancel(window.native().id(), AnimationKind::Move);

  if state
    .prev_effects_window
    .as_ref()
    .is_some_and(|prev| prev.id() == window.id())
  {
    state.prev_effects_window = None;
  }

  // Only clear transparency if GlazeWM previously applied it, preserving
  // self-layered ignored windows (e.g. overlays, bars).
  #[cfg(target_os = "windows")]
  if window.has_applied_transparency() {
    use wm_platform::NativeWindowWindowsExt;
    _ = window.native().clear_transparency();
    window.set_has_applied_transparency(false);
  }

  state.ignored_windows.push(window.native().clone());
  detach_container(window.clone().into())?;

  // After detaching the container, flatten any redundant split containers.
  // For example, in the layout V[1 H[2]] where container 1 is detached to
  // become V[H[2]], this will then need to be flattened to V[2].
  for ancestor in ancestors.iter().rev() {
    flatten_child_split_containers(ancestor)?;
  }

  // Sibling containers need to be redrawn if the window was tiling.
  if window.state() == WindowState::Tiling {
    let ancestor_to_redraw = ancestors
      .into_iter()
      .find(|ancestor| !ancestor.is_detached())
      .context("No ancestor to redraw.")?;

    state
      .pending_sync
      .queue_containers_to_redraw(ancestor_to_redraw.tiling_children());
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use tokio::sync::mpsc;
  use wm_common::TilingDirection;
  use wm_platform::Dispatcher;

  use super::ignore_window;
  use crate::{
    models::{
      Monitor, NonTilingWindow, SplitContainer, TilingWindow, Workspace,
    },
    traits::{CommonGetters, WindowGetters},
    wm_state::WmState,
  };

  fn mock_state() -> WmState {
    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let (exit_tx, _exit_rx) = mpsc::unbounded_channel();
    WmState::new(Dispatcher::mock(), event_tx, exit_tx)
  }

  #[test]
  fn detaches_window_and_redraws_only_remaining_tiles() {
    let mut state = mock_state();
    let left = TilingWindow::mock().call();
    let ignored = TilingWindow::mock().call();
    let right = TilingWindow::mock().call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![
        left.clone().into(),
        ignored.clone().into(),
        right.clone().into(),
      ])
      .non_tiling_windows(vec![NonTilingWindow::mock().call()])
      .call();
    let _monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();
    state.prev_effects_window = Some(ignored.clone().into());

    ignore_window(ignored.clone().into(), &mut state).unwrap();

    assert!(ignored.is_detached());
    assert!(workspace.child_by_id(&ignored.id()).is_none());
    assert_eq!(state.ignored_windows, [ignored.native().clone()]);
    assert!(state.prev_effects_window.is_none());
    let redraw = state.pending_sync.containers_to_redraw();
    assert_eq!(redraw.len(), 2);
    assert!(redraw.contains_key(&left.id()));
    assert!(redraw.contains_key(&right.id()));
  }

  #[test]
  fn flattens_the_remaining_split_before_queueing_redraw() {
    let mut state = mock_state();
    let ignored = TilingWindow::mock().call();
    let remaining = TilingWindow::mock().call();
    let split = SplitContainer::mock()
      .tiling_direction(TilingDirection::Horizontal)
      .tiling_containers(vec![remaining.clone().into()])
      .call();
    let workspace = Workspace::mock()
      .tiling_direction(TilingDirection::Vertical)
      .tiling_containers(vec![
        ignored.clone().into(),
        split.clone().into(),
      ])
      .call();
    let _monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();

    ignore_window(ignored.into(), &mut state).unwrap();

    assert!(split.is_detached());
    assert_eq!(workspace.child_count(), 1);
    assert_eq!(workspace.children()[0].id(), remaining.id());
    assert_eq!(remaining.parent().unwrap().id(), workspace.id());
    let redraw = state.pending_sync.containers_to_redraw();
    assert_eq!(redraw.len(), 1);
    assert!(redraw.contains_key(&remaining.id()));
  }

  #[test]
  fn floating_window_leaves_other_effects_and_tiles_alone() {
    let mut state = mock_state();
    let tile = TilingWindow::mock().call();
    let floating = NonTilingWindow::mock().call();
    let workspace = Workspace::mock()
      .tiling_containers(vec![tile.clone().into()])
      .non_tiling_windows(vec![floating.clone()])
      .call();
    let _monitor =
      Monitor::mock().workspaces(vec![workspace.clone()]).call();
    state.prev_effects_window = Some(tile.clone().into());

    ignore_window(floating.clone().into(), &mut state).unwrap();

    assert!(floating.is_detached());
    assert_eq!(workspace.child_count(), 1);
    assert_eq!(workspace.children()[0].id(), tile.id());
    assert_eq!(state.prev_effects_window, Some(tile.into()));
    assert!(state.pending_sync.containers_to_redraw().is_empty());
  }
}
