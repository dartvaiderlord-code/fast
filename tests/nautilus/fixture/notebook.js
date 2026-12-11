const open = indexedDB.open("notebook", 1);
const result = req => new Promise((ok, fail) => {
  req.onsuccess = () => ok(req.result);
  req.onerror = () => fail(req.error);
});
open.onupgradeneeded = () => open.result.createObjectStore("notes");
const db = await result(open);
const output = document.querySelector("output");
output.textContent = (await result(db.transaction("notes").objectStore("notes").get("latest"))) || "";
const response = await fetch("./number.json");
const { value } = await response.json();
const worker = new Worker("worker.js");
const answer = new Promise((ok, fail) => { worker.onmessage = e => ok(e.data); worker.onerror = fail; });
worker.postMessage(value);
const n = await answer;
worker.terminate();
document.querySelector("form").onsubmit = async e => {
  e.preventDefault();
  const note = document.querySelector("#name").value + " / " + n;
  const tx = db.transaction("notes", "readwrite");
  tx.oncomplete = () => { output.textContent = note; };
  tx.objectStore("notes").put(note, "latest");
};
document.body.dataset.ready = "yes";
