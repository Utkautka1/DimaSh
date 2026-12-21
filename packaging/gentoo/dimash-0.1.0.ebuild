# Copyright 2026 Utkautka1
# Distributed under the terms of the MIT or Apache-2.0 license

EAPI=8

inherit cargo

DESCRIPTION="Fast, safe, predictable Linux shell written in Rust with zero external deps"
HOMEPAGE="https://github.com/Utkautka1/DimaSh"
SRC_URI="https://github.com/Utkautka1/DimaSh/archive/refs/tags/v${PV}.tar.gz -> ${P}.tar.gz"
S="${WORKDIR}/DimaSh-${PV}"

LICENSE="|| ( MIT Apache-2.0 )"
SLOT="0"
KEYWORDS="~amd64 ~arm64"

src_compile() {
	cargo_src_compile --package dimash-cli
}

src_install() {
	dobin target/release/dimash
	dodoc README.md README.ru.md CHANGELOG.md
}
