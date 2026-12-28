"use strict";
// La clave de cada texto es el español; también traduce lo que llega del motor.
const LANGUAGES = [["es", "Español"], ["en", "English"], ["fr", "Français"], ["de", "Deutsch"], ["zh", "中文"], ["ru", "Русский"]];

const TEXTS = [
  ["Contactos", "Contacts", "Contacts", "Kontakte", "联系人", "Контакты"],
  ["Añadir", "Add", "Ajouter", "Hinzufügen", "添加", "Добавить"],
  ["Ajustes", "Settings", "Réglages", "Einstellungen", "设置", "Настройки"],
  ["Tu ID", "Your ID", "Votre ID", "Deine ID", "你的 ID", "Ваш ID"],
  ["Copiar mi ID", "Copy my ID", "Copier mon ID", "Meine ID kopieren", "复制我的 ID", "Скопировать мой ID"],
  ["Actualizar ahora", "Update now", "Mettre à jour", "Jetzt aktualisieren", "立即更新", "Обновить"],
  ["Añade tu primer contacto", "Add your first contact", "Ajoutez votre premier contact", "Füge deinen ersten Kontakt hinzu", "添加第一个联系人", "Добавьте первый контакт"],
  ["Pásale tu ID a la otra persona y pídele el suyo. Los dos necesitáis tener Tirolina abierto.", "Share your ID with the other person and ask for theirs. You both need Tirolina open.", "Donnez votre ID à l’autre personne et demandez-lui le sien. Tirolina doit être ouverte des deux côtés.", "Gib der anderen Person deine ID und frag nach ihrer. Beide müssen Tirolina geöffnet haben.", "把你的 ID 发给对方，并向对方索要 ID。双方都需要打开 Tirolina。", "Отправьте свой ID собеседнику и попросите его ID. Tirolina должна быть открыта у обоих."],
  ["Añadir contacto", "Add contact", "Ajouter un contact", "Kontakt hinzufügen", "添加联系人", "Добавить контакт"],
  ["Editar", "Edit", "Modifier", "Bearbeiten", "编辑", "Изменить"],
  ["Suelta aquí archivos o carpetas", "Drop files or folders here", "Déposez ici des fichiers ou des dossiers", "Dateien oder Ordner hier ablegen", "将文件或文件夹拖到这里", "Перетащите сюда файлы или папки"],
  ["o cópialos en el Explorador y pulsa Ctrl+V", "or copy them in Explorer and press Ctrl+V", "ou copiez-les dans l’Explorateur puis Ctrl+V", "oder im Explorer kopieren und Strg+V drücken", "或在资源管理器中复制后按 Ctrl+V", "или скопируйте в Проводнике и нажмите Ctrl+V"],
  ["Enviar archivos", "Send files", "Envoyer des fichiers", "Dateien senden", "发送文件", "Отправить файлы"],
  ["Enviar carpeta", "Send folder", "Envoyer un dossier", "Ordner senden", "发送文件夹", "Отправить папку"],
  ["Envíos", "Transfers", "Transferts", "Übertragungen", "传输记录", "Передачи"],
  ["No está en tus contactos. Acepta solo si sabes quién es.", "Not in your contacts. Only accept if you know who it is.", "Absent de vos contacts. N’acceptez que si vous savez qui c’est.", "Nicht in deinen Kontakten. Nimm nur an, wenn du weißt, wer es ist.", "此人不在联系人中。确认身份后再接收。", "Этого человека нет в контактах. Принимайте, только если знаете, кто это."],
  ["Guardar como contacto", "Save as contact", "Enregistrer comme contact", "Als Kontakt speichern", "保存为联系人", "Сохранить в контакты"],
  ["Aceptar", "Accept", "Accepter", "Annehmen", "接收", "Принять"],
  ["Rechazar", "Decline", "Refuser", "Ablehnen", "拒绝", "Отклонить"],
  ["Nombre", "Name", "Nom", "Name", "名称", "Имя"],
  ["Su ID", "Their ID", "Son ID", "ID der Person", "对方的 ID", "ID собеседника"],
  ["Recibir sus archivos sin preguntarme", "Receive their files without asking me", "Recevoir ses fichiers sans me demander", "Dateien ohne Nachfrage empfangen", "直接接收此人的文件，无需询问", "Принимать файлы без подтверждения"],
  ["Guardar", "Save", "Enregistrer", "Speichern", "保存", "Сохранить"],
  ["Cancelar", "Cancel", "Annuler", "Abbrechen", "取消", "Отмена"],
  ["Borrar contacto", "Delete contact", "Supprimer le contact", "Kontakt löschen", "删除联系人", "Удалить контакт"],
  ["Tu nombre", "Your name", "Votre nom", "Dein Name", "你的名称", "Ваше имя"],
  ["Carpeta de descargas", "Download folder", "Dossier de téléchargement", "Download-Ordner", "下载文件夹", "Папка загрузок"],
  ["Cambiar", "Change", "Changer", "Ändern", "更改", "Изменить"],
  ["Tema", "Theme", "Thème", "Design", "主题", "Тема"],
  ["Letra", "Font", "Police", "Schriftart", "字体", "Шрифт"],
  ["Idioma", "Language", "Langue", "Sprache", "语言", "Язык"],
  ["Solo recibir de mis contactos", "Only receive from my contacts", "Recevoir uniquement de mes contacts", "Nur von meinen Kontakten empfangen", "仅接收联系人的文件", "Принимать только от контактов"],
  ["Solo red local (sin internet)", "Local network only (no internet)", "Réseau local uniquement (sans internet)", "Nur lokales Netzwerk (ohne Internet)", "仅局域网（不使用互联网）", "Только локальная сеть (без интернета)"],
  ["«Enviar con Tirolina» en el clic derecho", "“Send with Tirolina” in the right-click menu", "« Envoyer avec Tirolina » au clic droit", "„Mit Tirolina senden“ im Rechtsklickmenü", "在右键菜单中显示“用 Tirolina 发送”", "«Отправить через Tirolina» в контекстном меню"],
  ["Arrancar con Windows", "Start with Windows", "Démarrer avec Windows", "Mit Windows starten", "开机时启动", "Запускать вместе с Windows"],
  ["Por internet se usan servidores públicos para encontraros. Los archivos viajan cifrados de PC a PC.", "Over the internet, public servers help you find each other. Files travel encrypted from PC to PC.", "Par internet, des serveurs publics servent à vous trouver. Les fichiers circulent chiffrés de PC à PC.", "Über das Internet helfen öffentliche Server, euch zu finden. Dateien gehen verschlüsselt von PC zu PC.", "通过互联网时，公共服务器仅用于帮助双方找到彼此。文件在电脑之间加密传输。", "Через интернет публичные серверы помогают найти друг друга. Файлы идут зашифрованными от ПК к ПК."],
  ["Enviar a…", "Send to…", "Envoyer à…", "Senden an …", "发送给…", "Отправить…"],
  ["Todavía no hay nadie.", "Nobody here yet.", "Personne pour l’instant.", "Noch niemand da.", "还没有联系人。", "Пока никого нет."],
  ["En línea", "Online", "En ligne", "Online", "在线", "В сети"],
  ["Sin conexión", "Offline", "Hors ligne", "Offline", "离线", "Не в сети"],
  ["Comprobando…", "Checking…", "Vérification…", "Wird geprüft …", "检查中…", "Проверка…"],
  ["Editar contacto", "Edit contact", "Modifier le contact", "Kontakt bearbeiten", "编辑联系人", "Изменить контакт"],
  ["Pulsa otra vez para borrar", "Click again to delete", "Cliquez encore pour supprimer", "Zum Löschen erneut klicken", "再点一次删除", "Нажмите ещё раз для удаления"],
  ["Buscando su equipo…", "Looking for their PC…", "Recherche de son PC…", "Suche den anderen PC …", "正在查找对方电脑…", "Поиск компьютера…"],
  ["Esperando a que acepte", "Waiting for them to accept", "En attente d’acceptation", "Warten auf Annahme", "等待对方接收", "Ожидание подтверждения"],
  ["Pendiente de tu respuesta", "Waiting for your answer", "En attente de votre réponse", "Wartet auf deine Antwort", "等待你的回应", "Ждёт вашего ответа"],
  ["Enviando {} %", "Sending {}%", "Envoi {} %", "Senden {} %", "正在发送 {}%", "Отправка {} %"],
  ["Recibiendo {} %", "Receiving {}%", "Réception {} %", "Empfangen {} %", "正在接收 {}%", "Получение {} %"],
  ["Terminando de guardar allí…", "Finishing saving on their side…", "Enregistrement chez le destinataire…", "Wird drüben gespeichert …", "对方正在保存…", "Сохранение на той стороне…"],
  ["Guardando…", "Saving…", "Enregistrement…", "Speichern …", "正在保存…", "Сохранение…"],
  ["Reconectando…", "Reconnecting…", "Reconnexion…", "Verbinde erneut …", "正在重新连接…", "Переподключение…"],
  ["Enviado y verificado", "Sent and verified", "Envoyé et vérifié", "Gesendet und geprüft", "已发送并校验", "Отправлено и проверено"],
  ["Recibido y verificado", "Received and verified", "Reçu et vérifié", "Empfangen und geprüft", "已接收并校验", "Получено и проверено"],
  ["En pausa al {} %", "Paused at {}%", "En pause à {} %", "Pausiert bei {} %", "已暂停（{}%）", "Пауза на {} %"],
  ["Rechazado", "Declined", "Refusé", "Abgelehnt", "已拒绝", "Отклонено"],
  ["Cancelado", "Cancelled", "Annulé", "Abgebrochen", "已取消", "Отменено"],
  ["No se ha completado", "Not completed", "Non terminé", "Nicht abgeschlossen", "未完成", "Не завершено"],
  ["Red local", "Local network", "Réseau local", "Lokales Netz", "局域网", "Локальная сеть"],
  ["Internet, directo", "Internet, direct", "Internet, direct", "Internet, direkt", "互联网直连", "Интернет, напрямую"],
  ["Por servidor intermedio: irá lento", "Through a relay server: it will be slow", "Via un serveur relais : ce sera lent", "Über Relay-Server: wird langsam", "经中转服务器，速度较慢", "Через сервер-посредник: будет медленно"],
  ["Frena el disco", "Limited by disk", "Limité par le disque", "Festplatte bremst", "速度受限于磁盘", "Тормозит диск"],
  ["Frena la red", "Limited by network", "Limité par le réseau", "Netzwerk bremst", "速度受限于网络", "Тормозит сеть"],
  ["Llevas {}", "Elapsed {}", "Écoulé : {}", "Bisher {}", "已用时 {}", "Прошло {}"],
  ["Transcurrido: {}", "Time taken: {}", "Durée : {}", "Dauer: {}", "耗时 {}", "Затрачено: {}"],
  ["en {}, a {}/s de media", "in {}, {}/s average", "en {}, {}/s en moyenne", "in {}, im Schnitt {}/s", "用时 {}，平均 {}/s", "за {}, в среднем {}/с"],
  ["{} en {} archivos", "{} in {} files", "{} en {} fichiers", "{} in {} Dateien", "{}，共 {} 个文件", "{}, файлов: {}"],
  ["{}, {} archivos", "{}, {} files", "{}, {} fichiers", "{}, {} Dateien", "{}，{} 个文件", "{}, файлов: {}"],
  ["{} (sin guardar)", "{} (not saved)", "{} (non enregistré)", "{} (nicht gespeichert)", "{}（未保存）", "{} (не сохранён)"],
  ["Tú", "You", "Vous", "Du", "你", "Вы"],
  ["Pausar", "Pause", "Suspendre", "Pausieren", "暂停", "Пауза"],
  ["Reanudar", "Resume", "Reprendre", "Fortsetzen", "继续", "Продолжить"],
  ["Reintentar", "Retry", "Réessayer", "Erneut versuchen", "重试", "Повторить"],
  ["Abrir carpeta", "Show in folder", "Ouvrir le dossier", "Ordner öffnen", "打开文件夹", "Открыть папку"],
  ["Copiar", "Copy", "Copier", "Kopieren", "复制", "Копировать"],
  ["Descartar", "Discard", "Abandonner", "Verwerfen", "丢弃", "Отбросить"],
  ["Quitar", "Remove", "Retirer", "Entfernen", "移除", "Убрать"],
  ["Copiado. Pégalo donde quieras con Ctrl+V.", "Copied. Paste it anywhere with Ctrl+V.", "Copié. Collez-le où vous voulez avec Ctrl+V.", "Kopiert. Mit Strg+V einfügen.", "已复制，按 Ctrl+V 粘贴。", "Скопировано. Вставьте через Ctrl+V."],
  ["{} quiere enviarte", "{} wants to send you", "{} veut vous envoyer", "{} möchte dir senden", "{} 想发送给你", "{} хочет отправить вам"],
  ["Alguien que se llama «{}» quiere enviarte", "Someone called “{}” wants to send you", "Quelqu’un nommé « {} » veut vous envoyer", "Jemand namens „{}“ möchte dir senden", "名为“{}”的人想发送给你", "Некто «{}» хочет отправить вам"],
  ["Se guardará en {}", "It will be saved to {}", "Sera enregistré dans {}", "Wird gespeichert in {}", "将保存到 {}", "Будет сохранено в {}"],
  ["Sin nombre", "Unnamed", "Sans nom", "Ohne Namen", "未命名", "Без имени"],
  ["Primero añade un contacto.", "Add a contact first.", "Ajoutez d’abord un contact.", "Füge zuerst einen Kontakt hinzu.", "请先添加联系人。", "Сначала добавьте контакт."],
  ["Preparando el envío…", "Preparing the transfer…", "Préparation de l’envoi…", "Übertragung wird vorbereitet …", "正在准备发送…", "Подготовка отправки…"],
  ["ID copiado. Pásaselo a la otra persona.", "ID copied. Send it to the other person.", "ID copié. Envoyez-le à l’autre personne.", "ID kopiert. Schick sie der anderen Person.", "ID 已复制，请发给对方。", "ID скопирован. Отправьте его собеседнику."],
  ["Actualizando. Tirolina se volverá a abrir sola.", "Updating. Tirolina will reopen by itself.", "Mise à jour. Tirolina va se rouvrir toute seule.", "Wird aktualisiert. Tirolina startet von selbst neu.", "正在更新，Tirolina 会自动重新打开。", "Обновление. Tirolina откроется сама."],
  ["Hay una versión nueva: {}.", "A new version is available: {}.", "Nouvelle version disponible : {}.", "Neue Version verfügbar: {}.", "发现新版本：{}。", "Доступна новая версия: {}."],
  ["En pausa desde el otro equipo", "Paused from the other PC", "Mis en pause depuis l’autre PC", "Vom anderen PC pausiert", "对方已暂停", "Приостановлено с другого ПК"],
  ["Cancelado en el otro equipo", "Cancelled on the other PC", "Annulé sur l’autre PC", "Am anderen PC abgebrochen", "对方已取消", "Отменено на другом ПК"],
  ["En el otro equipo: {}", "On the other PC: {}", "Sur l’autre PC : {}", "Am anderen PC: {}", "对方电脑：{}", "На другом ПК: {}"],
  ["solo recibe de sus contactos", "only receives from contacts", "ne reçoit que de ses contacts", "empfängt nur von Kontakten", "对方仅接收联系人的文件", "принимает только от контактов"],
  ["tiene demasiadas peticiones pendientes", "has too many pending requests", "a trop de demandes en attente", "hat zu viele offene Anfragen", "对方待处理请求过多", "слишком много ожидающих запросов"],
  ["No lo ha aceptado", "They declined it", "Refusé par le destinataire", "Nicht angenommen", "对方未接收", "Получатель отклонил"],
  ["El otro equipo ha dejado de esperar", "The other PC stopped waiting", "L’autre PC n’attend plus", "Der andere PC wartet nicht mehr", "对方已停止等待", "Другой ПК перестал ждать"],
  ["Se ha cortado; sigue solo cuando vuelva", "Interrupted; it resumes when the sender returns", "Interrompu ; reprendra au retour de l’expéditeur", "Unterbrochen; geht weiter, sobald die Verbindung zurück ist", "已中断，对方恢复后继续", "Прервано; продолжится после восстановления связи"],
  ["Se ha cortado antes de que lo aceptaran", "The connection dropped before they accepted", "Coupure avant l’acceptation", "Vor der Annahme unterbrochen", "对方接收前连接中断", "Связь прервалась до подтверждения"],
  ["No se ha podido conectar. ¿Tiene Tirolina abierto el otro equipo?", "Could not connect. Is Tirolina open on the other PC?", "Connexion impossible. Tirolina est-elle ouverte sur l’autre PC ?", "Keine Verbindung. Ist Tirolina am anderen PC geöffnet?", "无法连接。对方打开 Tirolina 了吗？", "Не удалось подключиться. Открыта ли Tirolina на другом ПК?"],
  ["Se ha perdido la conexión y no vuelve", "The connection was lost and did not come back", "Connexion perdue définitivement", "Verbindung verloren", "连接丢失且未能恢复", "Связь потеряна и не восстановилась"],
  ["Conexión cortada, reintentando", "Connection dropped, retrying", "Connexion coupée, nouvel essai", "Verbindung getrennt, neuer Versuch", "连接中断，正在重试", "Связь прервана, повторная попытка"],
  ["Se cerró la app a mitad", "The app was closed halfway", "Application fermée en cours de route", "Die App wurde mittendrin geschlossen", "传输中途应用被关闭", "Приложение закрыли во время передачи"],
  ["ese ID no es válido: comprueba que lo has copiado entero", "that ID is not valid: check you copied all of it", "ID non valide : vérifiez qu’il est complet", "ungültige ID: prüfe, ob sie vollständig ist", "ID 无效，请检查是否复制完整", "неверный ID: проверьте, что скопирован целиком"],
  ["pon un nombre de entre 1 y 60 caracteres", "use a name of 1 to 60 characters", "le nom doit faire 1 à 60 caractères", "Name mit 1 bis 60 Zeichen eingeben", "名称长度需为 1 到 60 个字符", "имя должно быть от 1 до 60 символов"],
  ["elige una carpeta de descargas", "choose a download folder", "choisissez un dossier de téléchargement", "wähle einen Download-Ordner", "请选择下载文件夹", "выберите папку загрузок"],
  ["no puedo usar esa carpeta", "cannot use that folder", "impossible d’utiliser ce dossier", "Ordner kann nicht verwendet werden", "无法使用该文件夹", "нельзя использовать эту папку"],
  ["ese es tu propio ID", "that is your own ID", "c’est votre propre ID", "das ist deine eigene ID", "这是你自己的 ID", "это ваш собственный ID"],
  ["ponle un nombre al contacto", "give the contact a name", "donnez un nom au contact", "gib dem Kontakt einen Namen", "请给联系人起个名称", "укажите имя контакта"],
  ["no puedes enviarte archivos a ti", "you cannot send files to yourself", "impossible de vous envoyer des fichiers", "du kannst dir nicht selbst senden", "不能给自己发送文件", "нельзя отправить файлы себе"],
  ["no hay nada que enviar", "there is nothing to send", "rien à envoyer", "nichts zu senden", "没有可发送的内容", "нечего отправлять"],
  ["no puedo enviar una unidad entera; elige una carpeta o archivos", "cannot send a whole drive; pick a folder or files", "impossible d’envoyer un disque entier", "ganze Laufwerke können nicht gesendet werden", "无法发送整个磁盘，请选择文件夹或文件", "нельзя отправить весь диск; выберите папку или файлы"],
  ["el disco se ha llenado", "the disk is full", "le disque est plein", "der Datenträger ist voll", "磁盘已满", "диск заполнен"],
  ["un bloque ha llegado corrupto", "a block arrived corrupted", "un bloc est arrivé corrompu", "ein Block kam beschädigt an", "收到的数据块已损坏", "блок пришёл повреждённым"],
  ["Esos archivos ya no están donde se guardaron.", "Those files are no longer where they were saved.", "Ces fichiers ne sont plus à leur emplacement.", "Die Dateien sind nicht mehr am Speicherort.", "这些文件已不在原保存位置。", "Этих файлов больше нет на месте."],
  ["No hay archivos copiados. Cópialos en el Explorador y vuelve a pulsar Ctrl+V.", "No files copied. Copy them in Explorer and press Ctrl+V again.", "Aucun fichier copié. Copiez-les puis refaites Ctrl+V.", "Keine Dateien kopiert. Im Explorer kopieren und erneut Strg+V.", "剪贴板中没有文件。请在资源管理器中复制后再按 Ctrl+V。", "Нет скопированных файлов. Скопируйте их и снова нажмите Ctrl+V."],
  ["Hay un envío en marcha. Actualiza cuando termine.", "A transfer is running. Update when it finishes.", "Un transfert est en cours. Mettez à jour ensuite.", "Eine Übertragung läuft. Danach aktualisieren.", "正在传输中，请完成后再更新。", "Идёт передача. Обновите после неё."],
  ["Atardecer", "Sunset", "Crépuscule", "Abendrot", "日落", "Закат"],
  ["Noche", "Night", "Nuit", "Nacht", "夜晚", "Ночь"],
  ["Selva", "Jungle", "Jungle", "Dschungel", "丛林", "Джунгли"],
  ["Neón", "Neon", "Néon", "Neon", "霓虹", "Неон"],
  ["Claro", "Light", "Clair", "Hell", "浅色", "Светлая"]
];

let language = "es";
const exact = new Map(TEXTS.map((row) => [row[0], row]));
const patterns = TEXTS.filter((row) => row[0].includes("{}")).map((row) => [
  new RegExp(`^${row[0].split("{}").map((s) => s.replace(/[.*+?^$()|[\]\\]/g, "\\$&")).join("(.*?)")}$`),
  row,
]);
const column = () => LANGUAGES.findIndex(([code]) => code === language);
const fill = (text, values) => values.reduce((out, value) => out.replace("{}", () => value), text);

function tr(source, ...values) {
  return fill(exact.get(source)?.[column()] ?? source, values);
}

/* Para mensajes ya montados (del motor o del otro equipo, siempre en español). */
function translate(message) {
  if (language === "es") return message;
  if (exact.has(message)) return tr(message);
  for (const [pattern, row] of patterns) {
    const found = message.match(pattern);
    if (found) return fill(row[column()], found.slice(1).map(translate));
  }
  // «contexto: causa»
  const cut = message.indexOf(": ");
  return cut < 0 ? message : `${translate(message.slice(0, cut))}: ${translate(message.slice(cut + 2))}`;
}

function setLanguage(saved) {
  const wanted = saved || navigator.language.slice(0, 2);
  language = LANGUAGES.some(([code]) => code === wanted) ? wanted : "en";
  document.documentElement.lang = language === "zh" ? "zh-CN" : language;
}

/* Traduce una vez lo que viene escrito en index.html. */
function translatePage() {
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node.textContent.replace(/\s+/g, " ").trim();
    if (exact.has(text)) node.textContent = node.textContent.replace(node.textContent.trim(), () => tr(text));
  }
  document.querySelectorAll("[title]").forEach((el) => (el.title = tr(el.title)));
}
