# Публичный каталог сессий на `wormland.clashcloud.dev`

Инструкция под VPS с HestiaCP. Каталог работает локально на `127.0.0.1:7790`; Hestia/Nginx публикует его по HTTPS. Игровые соединения идут напрямую на TCP-порт игрового сервера, обычно `7777`.

## 1. DNS и домен в Hestia

1. В панели DNS домена `clashcloud.dev` создайте запись `A`: имя `wormland`, значение — IPv4 вашего VPS. Если у VPS нет настроенного IPv6, удалите для `wormland` неверную запись `AAAA`.
2. В HestiaCP добавьте Web Domain `wormland.clashcloud.dev`.
3. Включите для него SSL/Let's Encrypt. Дождитесь выпуска сертификата.
4. Через SSH на VPS от root скопируйте шаблоны из этой папки проекта в `/usr/local/hestia/data/templates/web/nginx/`:

```sh
install -m 0644 deploy/hestia-registry/nginx/worms3d-directory.tpl /usr/local/hestia/data/templates/web/nginx/
install -m 0644 deploy/hestia-registry/nginx/worms3d-directory.stpl /usr/local/hestia/data/templates/web/nginx/
```

В карточке домена Hestia выберите `worms3d-directory` как шаблон Nginx. Не меняйте шаблоны `default.tpl`/`default.stpl`: Hestia перезаписывает их при пересборке домена. Если конфигурация не обновилась, пересоберите домен из панели Hestia. Затем проверьте конфигурацию Nginx (`nginx -t`) и перезагрузите Nginx через Hestia.

## 2. Собрать и запустить службу каталога

На VPS установите Rust способом, рекомендованным для вашей Debian/Ubuntu-системы, скопируйте исходники проекта на VPS и из корня проекта выполните:

```sh
cargo build --release -p worms3d-directory
sudo useradd --system --no-create-home --shell /usr/sbin/nologin worms3d
sudo install -m 0755 target/release/worms3d-directory /usr/local/bin/worms3d-directory
sudo install -m 0644 deploy/hestia-registry/worms3d-directory.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now worms3d-directory
```

Проверьте службу и локальный ответ:

```sh
systemctl status worms3d-directory --no-pager
curl http://127.0.0.1:7790/health
curl https://wormland.clashcloud.dev/health
```

Оба запроса должны вернуть `ok`. Для внешнего адреса нужны доступные TCP-порты `80` и `443`; порт `7790` наружу открывать не нужно.

## 3. Опубликовать игровой сервер

Каждая отдельная игровая сессия запускается на своём игровом сервере и порту. Этот порт нужно разрешить во внешнем firewall VPS/роутера и в firewall ОС. Например, для сервера на VPS:

```sh
./worms3d-server --mode both --bind 0.0.0.0:7777 --web-bind 127.0.0.1:7780 \
  --name "Острова друзей" \
  --directory-url https://wormland.clashcloud.dev \
  --public-addr game.clashcloud.dev:7777
```

Если для игры нет отдельного игрового домена, вместо `game.clashcloud.dev` укажите публичный IPv4 VPS с портом. Для сервера на домашнем ПК укажите его публичный адрес и настройте проброс TCP-порта `7777` на роутере. В поле `--public-addr` нельзя указывать `127.0.0.1` или адрес локальной сети, если к серверу должны подключаться игроки из интернета.

В браузере клиента по умолчанию используется каталог `https://wormland.clashcloud.dev`; этот URL также можно задать переменной `WORMS3D_DIRECTORY_URL`. Публикация списка не заменяет открытие игрового TCP-порта.

## Где смотреть ошибки

```sh
journalctl -u worms3d-directory -n 100 --no-pager
```

Сессии исчезают автоматически, если сервер перестал отправлять heartbeat более 90 секунд. Сейчас сам каталог хранит список в памяти процесса: при перезапуске службы список появится снова по heartbeat игровых серверов.
