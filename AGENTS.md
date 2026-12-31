# Kehpt development

For Rust work, see [.rust-skills/AGENTS.md](.rust-skills/AGENTS.md).
Start with the [Rust router](.rust-skills/skills/rust-router/SKILL.md) and consult
the relevant guides under `.rust-skills/skills/`. Keep Kehpt's existing Cargo
configuration when applying guidance for new projects.

If the guides are missing after cloning, run
`git submodule update --init -- .rust-skills` from the repository root.
The submodule is optional for building, testing and running Kehpt.

## Interface design

Use the GNOME Human Interface Guidelines for desktop and browser views.
Use [Designing GNOME UI](https://github.com/majiayu000/claude-skill-registry-data/blob/a21980a5b576646393ed574f158d7dd92fae4c3f/data/designing-gnome-ui/SKILL.md)
for pattern selection and [GTK UI/UX Engineer](https://github.com/gotar/opencode-config/tree/aa541e7066fcea4d054540410ddbeb44e165556b/skills/gtk-ui-ux-engineer)
for layout, theme and accessibility. For GTK code use [desktop-gtk](https://github.com/j4flmao/agent-skills/blob/bee4cfce58544ee4cb602cd12a4be61ee8956886/skills/desktop/gtk/SKILL.md)
and [gtk](https://lobehub.com/skills/iannelsondev-adc-gtk/skill.md) with GTK 4 and libadwaita.
Apply the same interaction patterns in egui and HTML. Check compact and wide
windows, keyboard navigation, light and dark modes, and increased contrast.

Run `python3 script/install-ui-skills.py` to verify and install the four
reviewed Markdown files locally. The first is a registry snapshot of
mhagrelius/dotfiles. The fourth is the published 1.0.1 guide, excluding
marketplace registration. The original GitHub paths for those two returned
404 at review time. No third-party skill text ships with the app.
