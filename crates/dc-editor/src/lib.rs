//! Слой редактора: сессия со сценой, правка поз, кадры, камера, отмена/повтор,
//! отрисовка кадра в список картинок с матрицами (рисует Swift).

pub mod affine;
pub mod api;
pub mod intern;
pub mod kinematics;
pub mod library;
pub mod render;
pub mod session;
pub mod tweens;
