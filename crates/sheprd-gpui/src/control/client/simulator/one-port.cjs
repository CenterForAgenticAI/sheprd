// Loaded into serve-sim before its own code. It keeps serve-sim to the one
// port it was given, whose every request needs the token: its DevTools would
// otherwise start a second server, which asks for nothing.
"use strict";
const { Server } = require("node:net");
const { listen } = Server.prototype;
const own = Number(process.argv[process.argv.indexOf("--port") + 1]);

Server.prototype.listen = function (...args) {
  const [first] = args;
  const options = first !== null && typeof first === "object" ? first : {};
  // A socket file is no port, and lies in a folder with an owner.
  const file = typeof first === "string" && Number.isNaN(Number(first));
  if (file || options.path !== undefined || Number(options.port ?? first) === own) {
    return listen.apply(this, args);
  }
  const refused = Object.assign(new Error("Sheprd keeps serve-sim to one port"), {
    code: "EACCES",
  });
  process.nextTick(() => this.emit("error", refused));
  return this;
};
