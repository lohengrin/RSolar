# Security Policy

## Supported versions

Only the latest release receives fixes.

## Reporting a vulnerability

Please do not open a public issue. Report it privately through this repository's **Security** tab, with
**Report a vulnerability**. Include the RSolar version, your operating system and the steps to reproduce.

This is a volunteer project, so there is no guaranteed response time.

## Scope notes

RSolar sends HID++ requests to Logitech receivers and makes no network connections. On Linux, the udev rule gives
the logged-in user raw access to the listed receivers, so any program run by that user can talk to them too.
