// Stands in for the AWS messaging SDK: huddles never use it, and it needs Node.
// The SDK's index subclasses some of its classes at load, so each name is one.
module.exports = new Proxy(
  {},
  { get: (cache, name) => (name === "__esModule" ? false : (cache[name] ??= class {})) },
);
