//! Hostile inputs shared by the regression, integration and browser tests.
#![allow(dead_code, reason = "each test binary uses a subset")]

/// SQL injection attempts.
pub const SQL_INJECTION: [&str; 6] = [
    "' OR 1=1 --",
    "' UNION SELECT NULL --",
    "'; DROP TABLE echoes; --",
    "\" OR \"1\"=\"1\" --",
    "AAAAAAAAAAAAAAAAAAAA' OR '1'='1",
    "'; DELETE FROM rate_limits; --",
];

/// Markup that sets `globalThis.__echoXss` if a browser ever interprets it.
pub const XSS: [&str; 4] = [
    "<script>globalThis.__echoXss = true</script>",
    "<img src=x onerror=\"globalThis.__echoXss = true\">",
    "<svg onload=\"globalThis.__echoXss = true\"></svg>",
    "\"><details open ontoggle=\"globalThis.__echoXss = true\">",
];
