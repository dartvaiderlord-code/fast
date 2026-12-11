onmessage = async e => {
  // A Wasm function returning 42, exercised in an actual worker.
  const bytes = Uint8Array.of(0,97,115,109,1,0,0,0,1,5,1,96,0,1,127,3,2,1,0,7,10,1,6,97,110,115,119,101,114,0,0,10,6,1,4,0,65,42,11);
  const { instance } = await WebAssembly.instantiate(bytes);
  postMessage(instance.exports.answer() * e.data);
};
