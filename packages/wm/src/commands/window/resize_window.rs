use wm_platform::LengthValue;

use super::{set_window_size, tiling_parent_length};
use crate::{
  models::WindowContainer,
  traits::{CommonGetters, PositionGetters, TilingSizeGetters},
  wm_state::WmState,
};

pub fn resize_window(
  window: &WindowContainer,
  width_delta: Option<LengthValue>,
  height_delta: Option<LengthValue>,
  state: &mut WmState,
) -> anyhow::Result<()> {
  let window_rect = window.to_rect()?;

  let target_width = match width_delta {
    Some(delta) => {
      let parent_width = match window.as_tiling_container() {
        Ok(tiling_window) => tiling_window
          .container_to_resize(true)?
          .and_then(|container| {
            let parent_rect = container.parent()?.to_rect().ok()?;
            tiling_parent_length(&container, &parent_rect, true).ok()
          }),
        _ => window.parent().and_then(|parent| {
          parent.to_rect().ok().map(|rect| rect.width())
        }),
      };

      parent_width.map(|parent_width| {
        window_rect.width() + delta.to_px(parent_width, None)
      })
    }
    _ => None,
  };

  let target_height = match height_delta {
    Some(delta) => {
      let parent_height = match window.as_tiling_container() {
        Ok(tiling_window) => tiling_window
          .container_to_resize(false)?
          .and_then(|container| {
            let parent_rect = container.parent()?.to_rect().ok()?;
            tiling_parent_length(&container, &parent_rect, false).ok()
          }),
        _ => window.parent().and_then(|parent| {
          parent.to_rect().ok().map(|rect| rect.height())
        }),
      };

      parent_height.map(|parent_height| {
        window_rect.height() + delta.to_px(parent_height, None)
      })
    }
    _ => None,
  };

  set_window_size(
    window.clone(),
    target_width.map(LengthValue::from_px),
    target_height.map(LengthValue::from_px),
    state,
  )?;

  Ok(())
}

#[cfg(test)]
mod tests {
  use tokio::sync::mpsc;
  use wm_common::{GapsConfig, TilingDirection};
  use wm_platform::{Dispatcher, LengthValue, Rect};

  use super::{resize_window, set_window_size};
  use crate::{
    models::{
      Monitor, SplitContainer, TilingWindow, WindowContainer, Workspace,
    },
    traits::TilingSizeGetters,
    wm_state::WmState,
  };

  fn check_nested_resize(direction: &TilingDirection) {
    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let (exit_tx, _exit_rx) = mpsc::unbounded_channel();
    let mut state = WmState::new(Dispatcher::mock(), event_tx, exit_tx);

    // The split has one sibling and a 20px gap. Its three children
    // each have two siblings and use 5px gaps on the other axis.
    let outer = GapsConfig {
      inner_gap: LengthValue::from_px(20),
      ..Default::default()
    };
    let child = || {
      TilingWindow::mock()
        .gaps_config(GapsConfig {
          inner_gap: LengthValue::from_px(5),
          ..Default::default()
        })
        .call()
    };
    let window = child();
    let split = SplitContainer::mock()
      .tiling_direction(direction.inverse())
      .gaps_config(outer.clone())
      .tiling_containers(vec![
        window.clone().into(),
        child().into(),
        child().into(),
      ])
      .call();
    let workspace = Workspace::mock()
      .tiling_direction(direction.clone())
      .tiling_containers(vec![
        split.clone().into(),
        TilingWindow::mock().gaps_config(outer).call().into(),
      ])
      .call();
    let _monitor = Monitor::mock()
      .working_area(Rect::from_xy(0, 0, 1020, 1020))
      .workspaces(vec![workspace])
      .call();
    let window = WindowContainer::from(window);
    let along_axis = |length| match direction {
      TilingDirection::Horizontal => (Some(length), None),
      TilingDirection::Vertical => (None, Some(length)),
    };

    // 1020px minus one 20px gap leaves 1000px for the two tiles.
    let (width, height) = along_axis(LengthValue::from_px(250));
    set_window_size(window.clone(), width, height, &mut state).unwrap();
    assert!((split.tiling_size() - 0.25).abs() < f32::EPSILON);

    let (width, height) = along_axis("20%".parse().unwrap());
    resize_window(&window, width, height, &mut state).unwrap();
    assert!((split.tiling_size() - 0.45).abs() < f32::EPSILON);

    let (width, height) = along_axis(LengthValue::from_px(-50));
    resize_window(&window, width, height, &mut state).unwrap();
    assert!((split.tiling_size() - 0.40).abs() < f32::EPSILON);
  }

  #[test]
  fn resizes_a_vertical_split_along_the_workspace_width() {
    check_nested_resize(&TilingDirection::Horizontal);
  }

  #[test]
  fn resizes_a_horizontal_split_along_the_workspace_height() {
    check_nested_resize(&TilingDirection::Vertical);
  }
}
