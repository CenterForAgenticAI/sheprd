# 이 앱에서 다른 머신(SSH 또는 클라우드 기기)의 Sheprd를 업데이트합니다. 사이드바 기기 머리글의 알약과 그것이 여는 확인 창입니다.
# $host는 사이드바의 기기 이름이고, $current와 $latest는 20261109.1 같은 릴리스 버전입니다.

remote-update-pill = 업데이트
remote-update-pill-updating = 업데이트하는 중…
remote-update-pill-failed = 업데이트 실패
remote-update-pill-tooltip = { $host }: Sheprd { $latest }을(를) 쓸 수 있습니다. 클릭하면 그곳에서 업데이트합니다.
remote-update-pill-tooltip-newer = { $host }: 더 새로운 Sheprd를 쓸 수 있습니다. 클릭하면 그곳에서 업데이트합니다.
remote-update-pill-tooltip-updating = { $host }에서 Sheprd를 업데이트하는 중
remote-update-pill-tooltip-failed = { $host }에서 Sheprd를 업데이트하지 못했습니다. 클릭하면 자세한 내용을 봅니다.
remote-update-title = { $host }의 Sheprd를 업데이트할까요?
remote-update-versions = { $host }에서 Sheprd { $current }을(를) 실행 중입니다. Sheprd { $latest }을(를) 쓸 수 있습니다.
remote-update-latest = { $host }에서 Sheprd { $latest }을(를) 쓸 수 있습니다.
remote-update-newer = { $host }에서 더 새로운 Sheprd를 쓸 수 있습니다.
remote-update-note = 그곳의 Sheprd가 서명된 릴리스를 내려받아 설치한 뒤 다시 시작합니다. 터미널과 에이전트는 계속 실행됩니다.
remote-update-confirm = 업데이트
remote-update-retry = 다시 시도
remote-update-cancel = 취소
remote-update-close = 닫기
remote-update-updating-title = { $host }의 Sheprd를 업데이트하는 중
remote-update-updating-body = 그곳의 Sheprd가 릴리스를 내려받아 설치한 뒤 다시 시작합니다. 몇 분 걸릴 수 있습니다.
remote-update-failed-title = { $host }의 Sheprd를 업데이트하지 못했습니다
remote-update-current-title = { $host }의 Sheprd가 최신 버전입니다
remote-update-current-body = 지금은 더 새로운 릴리스가 없습니다.
remote-update-switch-all = 모두 업데이트({ $count })…
remote-update-fleet-title = 플릿 전체의 Sheprd를 업데이트할까요?
remote-update-all-title = 모든 곳의 Sheprd를 업데이트할까요?
remote-update-fleet-none-title = 지금 업데이트할 수 있는 플릿의 Sheprd가 없습니다
remote-update-all-none-title = 지금 업데이트할 수 있는 Sheprd가 없습니다
remote-update-none-body = 업데이트할 컴퓨터를 연결하거나, 이미 진행 중인 업데이트가 끝나기를 기다리세요.
remote-update-item-versions = { $current } → { $latest }
remote-update-item-latest = → { $latest }
remote-update-item-offered = 업데이트 있음
remote-update-item-check = 확인하고 더 새로우면 업데이트
remote-update-item-check-version = { $current } · 업데이트 확인
remote-update-item-this-computer = 이 컴퓨터 · 마지막에 업데이트
remote-update-item-this-computer-only = 이 컴퓨터
remote-update-skipped-heading = 건너뜀
remote-update-all-note = 각 컴퓨터가 서명된 릴리스를 내려받아 설치하고 다시 시작합니다. 터미널과 에이전트는 계속 실행됩니다.
remote-update-all-confirm = { $count ->
    [1] 컴퓨터 1대 업데이트
   *[other] { $count }대 모두 업데이트
}
