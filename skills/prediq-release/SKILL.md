---
name: prediq-release
description: Audit PrediQ release readiness, package contents and conformance evidence before distribution.
---
# Release audit
Compare evidence against sections 2.13 and 6.3 of docs/PrediQ Technical Specification.md per binding. Read docs/windows-validation.md for remaining provider checks. Treat a local suite pass separately from platform qualification.
Run make test-all. Verify the five package IDs and native assets using sdk/csharp/Test-Packages.ps1 through make test-packages. Compare the SHA-256 of the actual download in packages/nuget with its adjacent README. A fresh archive in target is a separate artifact.
Check wheel installation, documentation links, support claims and version consistency. Report blockers and untested combinations. Leave Git to the maintainer. Ask before version changes or replacing published downloads. Packages are distributed in the repository.
