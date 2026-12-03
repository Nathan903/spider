//! Converts the rows fetched by the recovery query in their returned order.

use spider_core::task::TerminationTaskDescriptor;
use spider_core::types::io::TaskOutput;
#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::JobLineage;
use super::LineageError;
use super::RecoverableJobRowProjection;
use super::RecoveryRow;
use super::StateError;
#[cfg(verus_keep_ghost)]
use super::admitted;
use super::assemble;
use super::lineage;

/// The first failed stage in recovery of a persisted row.
///
/// # Type Parameters
///
/// * `CodecError` - An error from the submission or output decoder.
#[cfg_attr(verus_keep_ghost, verifier::verify)]
pub(in super::super) enum RowFailure<CodecError> {
    Lineage(LineageError),
    Submission(CodecError),
    Outputs(CodecError),
    State(StateError),
}

#[cfg(verus_keep_ghost)]
verus! {
pub(in super::super) open spec fn assembled<SubmissionType, CodecError, Descriptor>(
    raw: RecoverableJobRowProjection, submission: SubmissionType, payload: Option<Vec<TaskOutput>>,
    family: Option<JobLineage>, descriptor: Descriptor,
    result: Result<RecoveryRow<SubmissionType>, RowFailure<CodecError>>,
) -> bool where Descriptor: FnOnce(&SubmissionType, bool) -> Option<TerminationTaskDescriptor>
{
    match result {
        Ok(row) => admitted(
            raw.id, raw.resource_group_id, raw.state, submission, payload, family,
            descriptor, Ok(row),
        ),
        Err(RowFailure::State(e)) => admitted(
            raw.id, raw.resource_group_id, raw.state, submission, payload, family,
            descriptor, Err(e),
        ),
        _ => false,
    }
}

pub(in super::super) open spec fn decoded<
    SubmissionType, CodecError, ReadSubmission, ReadOutputs, Descriptor,
>(
    raw: RecoverableJobRowProjection, read_submission: ReadSubmission, read_outputs: ReadOutputs,
    descriptor: Descriptor, result: Result<RecoveryRow<SubmissionType>, RowFailure<CodecError>>,
) -> bool where ReadSubmission: FnOnce(Vec<u8>, Vec<u8>) -> Result<SubmissionType, CodecError>,
    ReadOutputs: FnOnce(Vec<u8>) -> Result<Vec<TaskOutput>, CodecError>,
    Descriptor: FnOnce(&SubmissionType, bool) -> Option<TerminationTaskDescriptor>
{
    match (raw.parent_id, raw.root_id) {
        (Some(p), None) =>
            result matches Err(RowFailure::Lineage(LineageError::MissingRoot(id))) && id == p,
        (None, Some(t)) =>
            result matches Err(RowFailure::Lineage(LineageError::MissingParent(id))) && id == t,
        _ => {
            let family = if raw.parent_id is Some {
                Some(JobLineage { parent_id: raw.parent_id->Some_0, root_id: raw.root_id->Some_0 })
            } else { None };
            exists|s: Result<SubmissionType, CodecError>| #[trigger] read_submission.ensures((
                raw.compressed_serialized_task_graph, raw.compressed_serialized_job_inputs), s)
                && match s {
                Err(e) => result matches Err(RowFailure::Submission(err)) && err == e,
                Ok(submission) => match raw.serialized_job_outputs {
                    None => assembled(raw, submission, None, family, descriptor, result),
                    Some(bytes) => exists|o: Result<Vec<TaskOutput>, CodecError>|
                        #[trigger] read_outputs.ensures((bytes,), o) && match o {
                            Err(e) => result matches Err(RowFailure::Outputs(err)) && err == e,
                            Ok(data) => assembled(
                                raw, submission, Some(data), family, descriptor, result,
                            ),
                        },
                },
            }
        },
    }
}
}

/// Checks lineage before decoding the graph and inputs, then decodes any stored outputs.
///
/// # Type Parameters
///
/// * `SubmissionType` - A decoded submission.
/// * `CodecError` - An error from the submission or output decoder.
///
/// # Returns
///
/// The validated row with its original job ID, resource group and lineage on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * [`RowFailure::Lineage`] if only one lineage ID is present.
/// * [`RowFailure::Submission`] if the graph or inputs cannot be decoded.
/// * [`RowFailure::Outputs`] if the row has outputs that cannot be decoded.
/// * [`RowFailure::State`] if the decoded data does not satisfy the persisted state.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires (raw.parent_id.is_some() == raw.root_id.is_some()) ==>
        read_submission.requires((raw.compressed_serialized_task_graph,
            raw.compressed_serialized_job_inputs)),
        raw.serialized_job_outputs matches Some(bytes) ==> read_outputs.requires((bytes,)),
        forall|s: &SubmissionType, k: bool| descriptor.requires((s, k)),
    ensures decoded(raw, read_submission, read_outputs, descriptor, r),
))]
pub(in super::super) fn decode<SubmissionType, CodecError>(
    raw: RecoverableJobRowProjection,
    read_submission: impl FnOnce(Vec<u8>, Vec<u8>) -> Result<SubmissionType, CodecError>,
    read_outputs: impl FnOnce(Vec<u8>) -> Result<Vec<TaskOutput>, CodecError>,
    descriptor: impl FnOnce(&SubmissionType, bool) -> Option<TerminationTaskDescriptor>,
) -> Result<RecoveryRow<SubmissionType>, RowFailure<CodecError>> {
    let family = match lineage(raw.parent_id, raw.root_id) {
        Ok(family) => family,
        Err(error) => return Err(RowFailure::Lineage(error)),
    };
    let submission = match read_submission(
        raw.compressed_serialized_task_graph,
        raw.compressed_serialized_job_inputs,
    ) {
        Ok(submission) => submission,
        Err(error) => return Err(RowFailure::Submission(error)),
    };
    let outputs = match raw.serialized_job_outputs {
        Some(bytes) => match read_outputs(bytes) {
            Ok(data) => Some(data),
            Err(error) => return Err(RowFailure::Outputs(error)),
        },
        None => None,
    };
    match assemble(
        raw.id,
        raw.resource_group_id,
        raw.state,
        submission,
        outputs,
        family,
        descriptor,
    ) {
        Ok(row) => Ok(row),
        Err(error) => Err(RowFailure::State(error)),
    }
}

/// Decodes the entire selection without skipping or reordering rows.
///
/// # Type Parameters
///
/// * `RowType` - A fetched database row.
/// * `ValueType` - A decoded row.
/// * `DecodeError` - The error that rejects recovery.
///
/// # Returns
///
/// One validated value per input row, in the same order, on success.
///
/// # Errors
///
/// Returns an error if:
///
/// * Forwards `decode`'s return values on failure.
#[cfg_attr(verus_keep_ghost, verus_spec(r =>
    requires forall|row: RowType| decode.requires((row,)),
    ensures match r {
        Ok(values) => values.len() == rows.len() && forall|i: int| 0 <= i < rows.len() ==>
            decode.ensures((#[trigger] rows@[i],), Ok(values@[i])),
        Err(e) => exists|prefix: Seq<ValueType>| prefix.len() < rows.len()
            && decode.ensures((rows@[prefix.len() as int],), Err(e))
            && forall|i: int| 0 <= i < prefix.len() ==>
                decode.ensures((rows@[i],), Ok(#[trigger] prefix[i])),
    },
))]
pub(in super::super) fn decode_all<RowType, ValueType, DecodeError>(
    rows: Vec<RowType>,
    decode: impl Fn(RowType) -> Result<ValueType, DecodeError>,
) -> Result<Vec<ValueType>, DecodeError> {
    let mut values = Vec::with_capacity(rows.len());
    #[cfg_attr(verus_keep_ghost, verus_spec(iter => invariant
        iter.elements == rows@, values.len() == iter.pos,
        forall|row: RowType| decode.requires((row,)),
        forall|i: int| 0 <= i < values.len()
            ==> decode.ensures((rows@[i],), Ok(#[trigger] values@[i])),
    ))]
    for row in rows {
        let value = decode(row)?;
        values.push(value);
    }
    Ok(values)
}
