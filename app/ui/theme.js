"use strict";
// Se carga antes de pintar para que no parpadee el tema por defecto.
for (const key of ["theme", "font"]) {
  try {
    const value = localStorage.getItem(key);
    if (value) document.documentElement.dataset[key] = value;
  } catch { /* sin almacenamiento: tema por defecto */ }
}
