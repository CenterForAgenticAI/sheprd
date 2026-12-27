# Сбои поиска сборки sheprd-relay-agent, которую Sheprd устанавливает на
# машину, разделяемую как обычный хост флота.

# $path — папка в состоянии этого приложения; $error — причина системы.
error-fleet-agent-build-cache = Не удалось создать папку для загрузки ретрансляторного агента в { $path }: { $error }
# $target — цель Rust, например aarch64-unknown-linux-musl; $error — причина.
error-fleet-agent-build-download = Не удалось загрузить sheprd-relay-agent этого выпуска для { $target }: { $error }
# $platform — платформа хоста, например «Linux x86_64».
error-fleet-agent-build-no-build = В этой сборке для разработки нет sheprd-relay-agent для { $platform }
error-fleet-agent-build-no-state-dir = Не удалось найти папку состояния этого приложения
# $platform — что сообщил хост, например «FreeBSD amd64».
error-fleet-agent-build-unsupported = Обычный хост работает на Linux или macOS на x86_64 или ARM64; этот хост сообщает { $platform }
