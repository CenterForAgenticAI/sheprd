# Почему VS Code не запустился на SSH-хосте для рабочих пространств этого хоста.
# «Командная строка» — собственная программа `code` VS Code, которую
# приложение загружает.

error-code-server-host-download = Не удалось загрузить командную строку VS Code на хосте.
# curl и wget — имена программ.
error-code-server-host-no-downloader = На хосте нет ни curl, ни wget для загрузки командной строки VS Code.
# { $name } — адрес, по которому приложение загружает VS Code хоста, например
# vscode-0123456789abcdef.localhost.
error-code-server-host-not-loopback = Этот компьютер разрешает { $name } в другую машину, поэтому токен VS Code хоста туда не отправляется.
error-code-server-host-setup = Не удалось подготовить папку VS Code в домашней папке хоста.
error-code-server-host-ssh = SSH не смог достичь хоста или пробросить порт VS Code.
error-code-server-host-unpack = Не удалось распаковать командную строку VS Code на хосте.
error-code-server-host-unsupported = Командная строка VS Code не сделана для системы или процессора этого хоста.
