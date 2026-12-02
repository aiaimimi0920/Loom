use super::{CapabilityCommandContribution, CapabilityPackageManifest, CapabilityValidationError};

pub(super) fn validate(
    command: &CapabilityCommandContribution,
    manifest: &CapabilityPackageManifest,
    namespace: &str,
) -> Result<(), CapabilityValidationError> {
    if command.input_context.is_some()
        && !command
            .permissions
            .iter()
            .any(|permission| permission == "hook.unit.attachments.read")
    {
        return Err(CapabilityValidationError::InvalidPermission(
            "inputContext requires hook.unit.attachments.read".to_owned(),
        ));
    }
    if let Some(type_id) = &command.toggle_attachment_type {
        if command.input_context.is_none()
            || !command
                .permissions
                .iter()
                .any(|permission| permission == "hook.unit.attachments.write")
            || !manifest
                .contributes
                .data_types
                .iter()
                .any(|item| item.id == *type_id)
            || !type_id.starts_with(namespace)
        {
            return Err(CapabilityValidationError::InvalidNamespace(type_id.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_context_cannot_read_without_permission_or_toggle_foreign_data() {
        let bytes = include_bytes!(
            "../../../../protocol/examples/capability/minimal-capability.manifest.json"
        );
        let mut manifest = crate::parse_capability_manifest(bytes).unwrap();
        let permission = "hook.unit.attachments.read".to_owned();
        manifest.contributes.commands[0].input_context =
            Some(crate::CapabilityCommandInputContext::OcrTextV1);
        assert!(matches!(
            crate::validate_capability_manifest(&manifest),
            Err(CapabilityValidationError::InvalidPermission(_))
        ));
        manifest.permissions = vec![permission.clone(), "hook.unit.attachments.write".to_owned()];
        manifest.contributes.commands[0].permissions = manifest.permissions.clone();
        crate::validate_capability_manifest(&manifest).expect("authorized read context");
        manifest.contributes.commands[0].toggle_attachment_type =
            Some("foreign.publisher/other.result".to_owned());
        assert!(matches!(
            crate::validate_capability_manifest(&manifest),
            Err(CapabilityValidationError::InvalidNamespace(_))
        ));
    }
}
