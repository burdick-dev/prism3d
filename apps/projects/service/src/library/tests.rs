use std::io;

use axum::http::StatusCode;

use super::{ApiError, PROCESSING_UNAVAILABLE, REQUEST_FAILED};

#[test]
fn a_temporary_file_failure_answers_as_unavailable_processing_whatever_its_cause() {
    let answer = ApiError::local_cause("write spool")(io::Error::other("no space left"));
    assert_eq!(answer, PROCESSING_UNAVAILABLE);
    assert_eq!(answer.0, StatusCode::SERVICE_UNAVAILABLE);
}

#[test]
fn a_failure_inside_the_library_answers_as_a_server_error_not_as_unavailable_storage() {
    let answer = ApiError::internal("read root binding");
    assert_eq!(answer, REQUEST_FAILED);
    assert_eq!(answer.0, StatusCode::INTERNAL_SERVER_ERROR);
}
