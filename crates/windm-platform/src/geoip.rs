use std::net::IpAddr;
use std::sync::OnceLock;

use maxminddb::geoip2;

static DBIP_BYTES: &[u8] = include_bytes!("../assets/dbip-country-lite.mmdb");
static READER: OnceLock<Option<maxminddb::Reader<&'static [u8]>>> = OnceLock::new();

fn reader() -> Option<&'static maxminddb::Reader<&'static [u8]>> {
    READER
        .get_or_init(|| maxminddb::Reader::from_source(DBIP_BYTES).ok())
        .as_ref()
}

/// Lookup ISO 3166-1 alpha-2 country code (e.g. "US", "CN", "JP") from the embedded DB-IP lite database.
pub fn lookup_country_code(ip: IpAddr) -> Option<String> {
    let r = reader()?;
    let lookup = r.lookup(ip).ok()?;
    let country: geoip2::Country = lookup.decode().ok()??;
    country.country.iso_code.map(|s| s.to_ascii_uppercase())
}
