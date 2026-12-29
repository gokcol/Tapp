import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, resolve } from 'node:path';
import ts from 'typescript';

// Compile the actual TSX components for Node's test runner. Only native Tauri
// APIs and image imports are substituted; React and its DOM renderer are real.
export function loadComponents(entry, nativeModules) {
  const cache = new Map();
  const require = createRequire(import.meta.url);
  function load(filename) {
    if (cache.has(filename)) return cache.get(filename).exports;
    const module = { exports: {} };
    cache.set(filename, module);
    const { outputText } = ts.transpileModule(readFileSync(filename, 'utf8'), {
      compilerOptions: {
        module: ts.ModuleKind.CommonJS,
        jsx: ts.JsxEmit.ReactJSX,
        esModuleInterop: true,
      },
    });
    const localRequire = name => {
      if (Object.hasOwn(nativeModules, name)) return nativeModules[name];
      if (name.endsWith('.css')) return {};
      if (name.endsWith('.png')) return name;
      if (name.startsWith('.')) {
        const path = resolve(dirname(filename), name);
        if (name.endsWith('.mjs')) return load(path);
        return load(existsSync(path + '.ts') ? path + '.ts' : path + '.tsx');
      }
      return require(name);
    };
    new Function('module', 'exports', 'require', outputText)(module, module.exports, localRequire);
    return module.exports;
  }
  return load(entry);
}
