# 喵随官网发布：把 site/ 同步到杭州 VPS /opt/meowfollow/site，安装 nginx 站点配置并 reload。
# 用法（主力机，项目根目录）：powershell -NoProfile -ExecutionPolicy Bypass -File site\deploy.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$site = Join-Path $root 'site'
$vps = 'root@121.40.87.82'
'[1/4] 上传到 /opt/meowfollow/site.new（scp -r，不走 tar：Windows 的 tar 会漏掉子目录文件）'
ssh $vps 'mkdir -p /opt/meowfollow/site.new/meow; rm -rf /opt/meowfollow/site.new/*'
scp -q (Join-Path $site 'index.html') (Join-Path $site 'beian.png') ($vps + ':/opt/meowfollow/site.new/')
scp -q (Join-Path $site 'meow\meow_core.js') (Join-Path $site 'meow\meow_core_bg.wasm') ($vps + ':/opt/meowfollow/site.new/meow/')
'[2/4] 校验后原子替换'
ssh $vps 'set -e; test -s /opt/meowfollow/site.new/index.html; test -s /opt/meowfollow/site.new/meow/meow_core_bg.wasm; if [ -d /opt/meowfollow/site ]; then rm -rf /opt/meowfollow/site.old; mv /opt/meowfollow/site /opt/meowfollow/site.old; fi; mv /opt/meowfollow/site.new /opt/meowfollow/site; rm -rf /opt/meowfollow/site.old'
'[3/4] 安装 nginx 配置'
scp -q (Join-Path $site 'nginx\meowf.lwertp.com.conf') ($vps + ':/etc/nginx/sites-available/meowf.conf')
ssh $vps 'ln -sf /etc/nginx/sites-available/meowf.conf /etc/nginx/sites-enabled/meowf.conf; nginx -t'
'[4/4] reload nginx 并本机自检'
ssh $vps "systemctl reload nginx; sleep 1; curl -fsS -o /dev/null -w 'local https: %{http_code}\n' --resolve meowf.lwertp.com:443:127.0.0.1 https://meowf.lwertp.com/; curl -fsS -o /dev/null -w 'local wasm: %{http_code} %{content_type}\n' --resolve meowf.lwertp.com:443:127.0.0.1 https://meowf.lwertp.com/meow/meow_core_bg.wasm"
'完成：https://meowf.lwertp.com/'
