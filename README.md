# skelot-revm

A snapshot fork of [bluealloy/revm](https://github.com/bluealloy/revm) used as the
public dependency of the SkelOT EVM AOT compiler artifact.

The fork carries small additions on top of upstream revm v29 / op-revm v10
(notably a `CancelSource` host trait consumed by the JIT runner). Standard revm
crates (`revm`, `revm-primitives`, `revm-interpreter`, `revm-bytecode`,
`revm-context-interface`, `revm-state`, `op-revm`) keep their upstream API.

This repository is **not** intended for production use. For the full upstream
revm please refer to the [bluealloy/revm repository](https://github.com/bluealloy/revm).

## License

Licensed under the [MIT license](LICENSE), matching upstream revm.
