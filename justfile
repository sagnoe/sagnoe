# Show all commands. Enter the development shell with nix develop.
default:
    @just --list --list-submodules

# Run formatting and Rust tests, or choose a suite below.
mod test 'test.just'

# Run every check, including both browsers, load and mutations.
check:
    @just test all
