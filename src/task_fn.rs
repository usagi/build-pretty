//! Closure task type alias for [`crate::BuildPretty`].

use crate::BoxedDynStdError;

/// Boxed closure executed as a build-script task, writing any human-readable log lines into `&mut String`.
pub type TaskFn = Box<dyn FnMut(&mut String) -> Result<(), BoxedDynStdError>>;
