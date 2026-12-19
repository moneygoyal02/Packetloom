# Standard licence texts

The notices file (`cargo xtask licenses --notices`) carries the licence text of every shipped
package from the package itself. A package that ships no licence file of its own is given the
standard text of the licence it declares, from this folder, named by its SPDX identifier: of an
`OR` expression the first licence is taken, and of an `AND` expression every one. Each text is
the licence's own wording; where the standard text has a line for the copyright holder, it names
the package's authors, who are named at the package's source.

Added when a shipped package needs one; `cargo xtask licenses --notices` says which packages
still lack a text.
