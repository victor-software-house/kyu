// Second module declaring a distinct `#Port` type for `schemars` `$defs` checks.
package other

// Unprivileged TCP port range.
#Port: int & >=1024 & <=49151
