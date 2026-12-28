# Tirolina

[English](README.md) | **Español**

Envío de archivos y carpetas de PC a PC. Sin nube: los archivos van directos y cifrados.

![Recibiendo un archivo](docs/transferencia.png)

| Petición de alguien nuevo | Ajustes: temas y letras | Tema Neón |
|---|---|---|
| ![Petición](docs/peticion.png) | ![Ajustes](docs/ajustes.png) | ![Neón](docs/neon.png) |

Disponible en español, inglés, francés, alemán, chino y ruso. En el clic derecho del Explorador tienes
«Enviar con Tirolina» (en Windows 11, dentro de «Mostrar más opciones») y en Ajustes puedes hacer que arranque con Windows.

## Descargar

Baja el instalador `Tirolina_x.y.z_x64-setup.exe` del [último release](https://github.com/fmarcaj01/Tirolina/releases/latest). Windows 10 u 11 de 64 bits.
El instalador no está firmado con un certificado de Windows, así que SmartScreen puede avisar.

## Usarla

1. Instala en los dos PCs. La primera vez, Windows preguntará por el cortafuegos: **permite** el acceso
   (marca también redes públicas si vas a usarla en una).
2. Cada uno copia su ID y se lo pasa al otro. Añadid el contacto.
3. Arrastra archivos o carpetas, usa los botones o copia en el Explorador y pulsa Ctrl+V.

Los dos tienen que tener Tirolina abierta. Al cerrar la ventana se queda en la bandeja.

| Quiero | Cómo |
|---|---|
| Que no me pregunte con alguien de confianza | Editar contacto › Recibir sin preguntarme |
| Que nadie ajeno me mande nada | Ajustes › Solo recibir de mis contactos |
| No tocar internet | Ajustes › Solo red local |

Si se corta la conexión, el envío reintenta solo y sigue por donde iba. Si se cerró la app, quien envía
pulsa **Reanudar** (o vuelve a soltar los mismos archivos).

## Qué velocidad esperar

Manda el eslabón más lento: tu disco, el suyo, la red local o **la subida** de quien envía.

| Enlace | Velocidad útil aprox. | 240 GB |
|---|---|---|
| 1 Gbps (cable o fibra) | 110 MB/s | unos 36 min |
| 2,5 Gbps en red local | 280 MB/s | unos 15 min |
| 600 Mbps de subida | 70 MB/s | cerca de 1 h |

Para bajar de 20 minutos hacen falta unos 1,6 Gbps reales de extremo a extremo.

## Cómo se encuentran dos PCs

- En la misma red, por mDNS, sin internet.
- Fuera, con los servidores públicos de [iroh](https://www.iroh.computer) (n0): publican cómo localizar tu ID
  y ayudan a abrir una conexión directa.
- Si el router o el operador (CG-NAT) lo impiden, el tráfico pasa **cifrado** por su servidor intermedio,
  que es compartido y lento. La app lo avisa. Para envíos grandes en ese caso, una VPN como Tailscale
  o abrir NAT suele arreglarlo.

## Seguridad

- La identidad es una clave Ed25519 en `%APPDATA%\dev.tirolina.desktop\identity.key`. No la compartas:
  quien la tenga es "tú". Para cambiar de PC conservando el ID, copia ese archivo.
- Conexión cifrada y autenticada en los dos sentidos (QUIC + TLS 1.3).
- Cada bloque de 4 MB lleva su hash BLAKE3.
- Se rechazan rutas que se salgan de la carpeta de descargas y nombres que Windows no admite.
- Nada aparece en Descargas hasta que está completo; lo parcial queda en `.tirolina-parcial`.

## Estructura

```
core/            motor (sin interfaz) y tirolina-cli para medir
app/src-tauri/   app Tauri 2
app/ui/          interfaz (HTML, CSS y JS sin compilar)
```

## Compilar

Con Rust y las herramientas de C++ de Visual Studio:

```
cargo test -p tirolina-core
cd app
npx @tauri-apps/cli@2 build
```

También hay un flujo de GitHub Actions (`.github/workflows/build.yml`) que prueba y compila en Windows.

Para medir sin interfaz, en cada PC:

```
cargo run --release -p tirolina-core -- recibir datos descargas
cargo run --release -p tirolina-core -- enviar datos <ID> archivo.bin
```

## Cambios respecto a la especificación inicial

- **Sin hashear todo antes de enviar.** Obligaba a leer 240 GB dos veces; ahora cada bloque se firma al leerlo.
- **iroh en lugar de QUIC + mDNS + NAT traversal a mano.** Trae identidad por clave y conexión remota.
- **BBR3 en lugar del control de congestión de fábrica.** En pruebas con un 0,1 % de pérdidas, Cubic caía a
  1–5 MB/s y BBR3 mantenía unos 157 MB/s.
- **Sin base de datos ni JSON-RPC.** Con Tauri bastan sus órdenes y eventos; el progreso es un mapa de bits.
- **Sin compresión.** Con .rar, .zip, vídeo o instaladores solo gasta CPU.

Las fuentes Barlow, Outfit y Chakra Petch son de licencia OFL. Las capturas son de la compilación de Linux.

## Actualizaciones y releases

La versión instalada (no la portable) busca al abrir el último release del repositorio, comprueba su firma y se actualiza. El repositorio tiene que ser público.

Para publicar una versión: cambiar `version` en `app/src-tauri/tauri.conf.json` y en los dos `Cargo.toml`, y subirlo a `main`: GitHub Actions crea el release solo. Hace falta el secreto `TAURI_SIGNING_PRIVATE_KEY` en GitHub.
