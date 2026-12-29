// Координати великого ока відносно центру. Час у секундах, погляд від −1 до 1.
(() => {
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const clamp = x => Math.min(1, Math.max(0, x));
  const { sin, cos, PI } = Math;
  const tau = 2 * PI;
  const round = x => Math.round(x * 100) / 100;
  const point = (a, r) => round(r * cos(a)) + ' ' + round(r * sin(a));
  const path = (d, fill, opacity = 1) => `<path d="${d}" fill="${fill}" opacity="${opacity}"/>`;
  const line = (d, stroke, width, opacity = 1) =>
    `<path d="${d}" fill="none" stroke="${stroke}" stroke-width="${width}" opacity="${opacity}"/>`;
  const disc = r => `M-${r} 0A${r} ${r} 0 1 0 ${r} 0A${r} ${r} 0 1 0 -${r} 0Z`;
  const group = (content, transform) => `<g transform="${transform}">${content}</g>`;
  const layer = (name, content) => `<g data-layer="${name}">${content}</g>`;
  const diamond = (x, y, r) => `M${x} ${y-r}l${r*.46} ${r} -${r*.46} ${r} -${r*.46} -${r}Z`;

  // У кожного екземпляра свої градієнти, навіть коли знак повторюється.
  let serial = 0;
  function paints(v, dark) {
    const id = 'eye' + ++serial;
    let defs = '';
    function paint(key, colors, axis) {
      const type = axis ? 'linearGradient' : 'radialGradient';
      const coords = axis ? `x1="${axis[0]}" y1="${axis[1]}" x2="${axis[2]}" y2="${axis[3]}"`
        : `cx="0" cy="0" r="${key === 'bg' ? 340 : key === 'halo' ? 72 : 100}"`;
      defs += `<${type} gradientUnits="userSpaceOnUse" id="${id+key}" ${coords}>`;
      colors.split(' ').forEach(s => {
        const [at, color, alpha = 1] = s.split(':');
        defs += `<stop offset="${at}%" stop-color="#${color}" stop-opacity="${alpha}"/>`;
      });
      defs += `</${type}>`;
      return 'url(#' + id + key + ')';
    }
    const bg = paint('bg', dark && v.darkBg ? v.darkBg : v.bg);
    const white = paint('white', v.white, [0,-100,12,110]);
    const ink = paint('ink', v.ink, [-220,-70,175,105]);
    const iris = paint('iris', v.iris);
    const vein = paint('vein', v.vein, v.id === 'shutter' ? [19,16,77,-23] : null);
    const halo = paint('halo', '0:ffffff 18:ffffff:.96 42:' + v.light + ':.78 100:' + v.light + ':0');
    const silk = paint('silk','0:'+v.deep.slice(1)+' 24:'+v.rim.slice(1)+' 50:'+v.hot.slice(1)+' 83:'+v.rim.slice(1)+' 100:'+v.deep.slice(1),[-301,105,308,-82]);
    const edge = paint('edge','0:'+v.rim.slice(1)+' 38:'+v.spark.slice(1)+' 74:'+v.rim.slice(1)+' 100:'+v.hot.slice(1),[-32,-85,35,103]);
    return {bg, white, ink, iris, vein, halo, silk, edge, defs: '<defs>' + defs + '</defs>'};
  }

  // Кожна пара кривих іде зліва направо. Край і тінь рухаються разом із повікою.
  function flower({ink,silk}) {
    return {
      rest: x => 26 - .20*x - .00082*x*x,
      top: 'M-190 41 C-117 -6 -110 -100 3 -105 C81 -110 132 -74 212 -85',
      bottom: 'M-190 41 C-128 39 -67 116 26 95 C125 74 148 -31 212 -85',
      ribbons:
        path('M-310 -21 C-135 -27 -160 -141 -2 -124 C-144 -125 -110 6 -310 27Z M310 -43 Q267 -66 202 14 Q265 -45 310 -24Z', silk,.7) +
        path('M-307 -64 C-168 -28 -138 -169 47 -134 C-142 -156 -147 -1 -307 -35Z M-310 93 Q-188 26 -57 110 Q-190 45 -310 142Z M312 17 C219 -50 186 126 34 125 C183 145 236 -12 312 68Z', ink) +
        path('M-310 141 C-231 41 -153 73 -100 94 C-206 54 -255 133 -310 163Z M303 87 Q256 29 169 81 Q261 14 303 55Z M-213 -45 Q-183 -53 -137 -93 Q-177 -52 -213 -45Z', silk) +
        line('M-314 83 Q-228 44 -160 67 M-310 165 Q-224 64 -142 89 M-311 178 Q-225 74 -152 90 M-268 -72 C-131 -66 -142 -185 75 -144 M76 135 C184 146 243 -8 307 82 M108 137 C195 128 238 12 311 97', '#e03647', 1.15, .68) +
        path('M-252 134 L-193 89 L-227 135 L-216 110Z M228 -19 L286 -66 L258 -34 L269 -49Z M-124 -87 L-84 -148 L-97 -118Z', '#de2038') +
        path('M-310 -83 C-194 -19 -154 -167 -6 -145 Q-94 -157 -158 -97 C-232 -31 -261 -66 -310 -83Z M-309 81 Q-237 39 -155 72 Q-242 47 -309 111Z M78 151 Q154 125 197 77 L177 108 L182 96Z M300 22 Q261 -6 219 27 Q259 -13 300 12Z',silk,.7) +
        line('M-310 -33 C-181 -17 -144 -167 0 -136 M-310 -28 C-183 -16 -160 -142 -47 -131 M-311 103 Q-240 41 -170 70 M202 66 Q269 -4 306 52 M193 50 Q260 -27 301 -3','#ed2e46',.95,.7) +
        path(diamond(-222,-64,8)+diamond(-238,-60,3)+diamond(220,82,10)+diamond(234,75,4)+diamond(162,128,3), '#ff8376'),
      lid:
        path('M-288 44 C-108 49 -167 -133 16 -125 C118 -122 181 -81 297 -156 L236 -99 Q265 -106 285 -124 C184 -4 122 112 19 111 C-83 121 -107 54 -228 49 L-180 39Z', ink) +
        path('M-289 44 C-101 46 -159 -151 53 -121 C-151 -137 -85 62 -289 44Z M35 -123 Q195 -87 268 -142 Q207 -76 35 -123Z M-137 65 C108 199 171 3 277 -104 C168 53 91 190 -137 65Z', '#130813') +
        path('M-190 35 C-132 2 -111 -101 -9 -105 C-101 -105 -123 6 -190 35Z M82 100 Q183 53 237 -72 Q158 71 82 100Z M185 -98 L264 -128 Q228 -106 185 -98Z', '#e1243d') +
        line('M-246 32 C-116 23 -169 -145 24 -132 M-201 13 C-130 -21 -144 -130 -18 -136 M-142 62 C12 159 129 122 222 -24 M-89 93 Q59 175 164 55 M60 -131 Q197 -102 245 -136', '#e34950', 1.25,.78) +
        line('M-157 56 Q-38 124 23 105 M26 108 Q125 98 189 3 M-70 -101 Q-37 -119 5 -115','#ff8e87',1,.65),
      shadow: 'M-190 41 C-117 -6 -110 -100 3 -105 C81 -110 132 -74 212 -85 C128 -42 59 -82 0 -81 C-99 -82 -101 -7 -190 41Z'
    };
  }

  function tide({ink}) {
    return {
      rest: x => 32 + .05*x - .0012*x*x,
      top: 'M-203 -41 C-122 -35 -85 -112 12 -101 C99 -91 125 -6 210 -8',
      bottom: 'M-203 -41 C-97 7 -130 99 -2 102 C102 104 131 15 210 -8',
      ribbons:
        path('M-305 -177 Q-258 -62 -111 -110 Q-225 -47 -305 -97Z M-308 3 Q-225 -36 -157 51 Q-242 -6 -308 37Z M307 -145 Q236 -43 149 -55 Q252 -28 307 -88Z M305 65 C208 12 152 177 -17 142 Q128 198 305 114Z', '#7cc5ee', .65) +
        path('M-302 10 Q-238 -47 -138 61 Q-246 -7 -302 49Z M301 -124 Q251 -37 174 -41 Q229 -25 301 -63Z M302 146 Q230 78 105 156 Q221 52 302 98Z', '#fff') +
        path('M-305 95 C-185 -74 -152 173 -3 133 C-158 199 -218 -38 -305 140Z M304 -49 Q251 -17 197 -24 Q263 -4 304 -27Z', '#ffc3a2') +
        path('M-308 134 Q-241 -3 -132 104 Q-251 22 -308 165Z M157 110 Q238 28 310 92 Q230 48 157 110Z M107 -86 Q249 -54 290 -170 Q272 -55 107 -86Z', '#f0795a') +
        line('M-310 -130 Q-270 -49 -119 -104 M-301 -148 Q-244 -48 -146 -101 M-211 53 Q-116 151 -68 143 M106 141 Q226 42 303 108 M137 142 Q230 55 303 117 M170 -95 Q244 -92 271 -171','#318fc5',1.2) +
        path(diamond(-209,-99,10)+diamond(-227,-104,4)+diamond(210,103,8)+diamond(226,102,4), '#0f7ad1'),
      lid:
        path('M-293 -108 C-169 14 -111 -153 37 -115 C135 -91 140 30 282 -44 Q219 3 191 6 C144 26 88 126 -12 113 C-171 94 -110 -12 -235 -34 Q-272 -61 -293 -108Z', ink) +
        path('M-286 -96 Q-221 -14 -126 -68 Q-223 -27 -286 -96Z M29 -113 C155 -106 147 32 275 -42 C139 49 144 -85 29 -113Z M-171 1 Q-116 41 -99 74 Q-148 13 -171 1Z', '#0f7ad1') +
        path('M-179 -61 C-82 -104 -71 -167 74 -113 C-66 -154 -88 -89 -179 -61Z M-11 116 C102 141 156 -9 288 -23 C164 7 111 149 -11 116Z', '#7cc5ee') +
        line('M-294 -119 Q-237 -40 -160 -72 M-141 -81 Q-19 -183 102 -101 M-187 -6 C-109 25 -151 101 -30 122 M-172 11 Q-145 32 -133 55 M24 130 C140 115 187 -12 296 -11', '#0f7ad1',1.35) +
        path('M-251 -51 Q-221 -21 -152 -43 Q-208 -28 -251 -51Z M58 105 Q119 75 162 30 Q110 92 58 105Z', '#ffc3a2'),
      shadow: 'M-198 -41 Q-135 -31 -78 -73 Q-32 -95 17 -92 Q118 -52 139 -27 Q97 -36 43 -65 Q-22 -95 -93 -55 Q-150 -25 -198 -34Z'
    };
  }

  function dawn({ink}) {
    // Відблиски на воді та дві тонкі сонячні дуги.
    const ripples = 'M-304 29 H-190 L-266 32Z M-290 47 H-124 L-200 51Z M-233 68 H-123 L-177 71Z M-133 125 H117 L-46 128Z M-71 136 H77 L12 139Z M105 84 H280 L151 87Z M165 58 H306 L207 62Z M120 98 H246 L166 100Z';
    return {
      rest: x => 42 - .0009*x*x,
      top: 'M-215 20 C-142 14 -103 -111 0 -111 C106 -111 144 15 215 20',
      bottom: 'M-215 20 C-115 20 -93 82 0 82 C94 82 112 20 215 20',
      ribbons:
        path('M-310 39 Q-197 -2 -94 81 Q-203 21 -310 86Z M310 38 Q225 -5 111 66 Q209 25 310 91Z M-310 105 C-179 44 -130 177 4 153 Q-134 198 -310 145Z M312 110 Q186 44 84 151 Q169 99 312 158Z','#ffc3a2') +
        path('M-301 54 Q-188 0 -80 92 Q-181 16 -301 78Z M303 54 Q192 8 115 77 Q185 39 303 76Z M-307 120 Q-235 68 -108 137 Q-240 81 -307 145Z M303 127 Q244 74 127 131 Q255 85 303 141Z','#f0795a') +
        path(ripples, '#fffaf1') +
        line('M-275 4H-143 M143 4H275 M-153 -40 A159 159 0 0 1 153 -40 M-119 -91 A150 150 0 0 1 119 -91 M-295 100 Q-213 46 -84 130 M82 137 Q207 52 298 104','#cd6649',1.05) +
        path(diamond(0,-147,19)+diamond(-153,-41,6)+diamond(153,-41,6)+diamond(245,4,9)+diamond(-245,4,9),'#f0795a') +
        path(diamond(0,-147,10)+diamond(0,148,7),'#fff'),
      lid:
        path('M-284 12 C-136 36 -141 -126 0 -126 C135 -126 142 35 284 12 C129 31 99 95 0 95 C-97 95 -143 29 -284 12Z',ink) +
        path('M-294 1 Q-202 18 -130 -63 Q-195 22 -294 1Z M294 1 Q202 18 130 -63 Q195 22 294 1Z M-136 55 Q0 166 136 55 Q0 149 -136 55Z','#0f7ad1') +
        line('M-230 4 C-139 -17 -122 -135 0 -135 C122 -135 139 -17 230 4 M-222 28 C-122 40 -92 108 0 108 C92 108 122 40 222 28','#10243f',1.15) +
        path('M-101 -85 Q0 -166 101 -85 Q0 -157 -101 -85Z M-198 25 Q-130 32 -75 76 Q-138 34 -198 25Z M198 25 Q130 32 75 76 Q138 34 198 25Z','#ffc3a2'),
      shadow: 'M-210 20 C-144 20 -90 -108 0 -109 C90 -108 144 20 210 20 Q151 14 96 -41 Q0 -134 -96 -41 Q-151 14 -210 20Z'
    };
  }

  function eclipse({ink,silk}) {
    const orbit = 'M-230 98 C-290 -2 150 -185 237 -98 C309 -21 -125 193 -230 98Z';
    return {
      rest: x => 14 - .24*x - .00036*x*x,
      top: 'M-219 58 C-119 -1 -111 -65 -13 -75 C60 -82 132 -44 222 -65',
      bottom: 'M-219 58 C-95 43 -42 103 39 71 C128 36 144 -25 222 -65',
      ribbons:
        group(line(orbit,'#aa88ec',1.2,.74),'rotate(-8)') +
        line(orbit,'#fbd79d',1.2) +
        path('M-301 113 Q-174 -116 140 -137 Q-179 -98 -301 143Z M306 -124 C162 90 75 166 -107 135 Q139 157 306 -158Z',silk,.64) +
        path('M-309 -42 Q-261 68 -127 -22 Q-255 36 -309 -77Z M310 12 Q265 -60 163 55 Q276 -31 310 62Z',ink) +
        path('M-294 -70 Q-243 16 -153 -31 Q-232 21 -294 -70Z M168 80 Q242 -13 307 68 Q229 4 168 80Z','#a579e9') +
        path(diamond(-229,-72,12)+diamond(-214,-79,4)+diamond(204,86,10)+diamond(190,100,3)+diamond(67,-128,6)+diamond(-135,130,4), '#ffdfaa'),
      lid:
        path('M-294 106 L-212 36 C-117 -37 -108 -115 37 -93 Q168 -69 293 -109 L214 -41 C97 53 80 131 -82 83 Q-182 56 -294 106Z',ink) +
        path('M-277 93 L-128 -27 L-161 11Z M-173 66 Q-28 70 23 85 Q-27 103 -173 66Z M121 21 L267 -96 L172 -36Z M-68 -77 Q-9 -114 155 -75 Q-5 -96 -68 -77Z','#8156bd') +
        line('M-280 76 L-143 -32 Q-80 -118 42 -101 L129 -89 M239 -54 L141 26 Q63 125 -52 99 L-153 76 M69 -104 L158 -94 L256 -111 M-246 100 L-162 87 L-98 100','#d9bcfb',1.1) +
        path('M-198 47 L-105 -39 L-156 14Z M142 -14 L235 -76 L163 -19Z M-59 84 L-9 88 L22 82 L-9 92Z','#fdda9b'),
      front: line('M-235 86 C-210 186 142 66 232 -52 Q263 -96 214 -110','#f5cea3',1.35) +
        path('M-160 121 Q4 121 187 -12 Q27 119 -160 121Z M139 19 L157 3 L157 11 L166 11Z','#ffe1af'),
      shadow: 'M-217 58 C-70 -59 -89 -69 -5 -72 Q161 -47 219 -64 Q134 -26 33 -58 Q-72 -75 -110 -15 Q-184 47 -217 58Z'
    };
  }

  function wings({ink,silk}) {
    const wing =
      path('M-308 -158 C-222 -146 -262 -24 -145 -37 Q-251 18 -308 -158Z M-298 -45 Q-241 34 -148 1 C-243 73 -267 -22 -308 -12Z M-307 103 Q-175 -10 -97 91 Q-181 15 -307 151Z',ink) +
      path('M-302 -125 Q-257 -24 -166 -27 Q-262 -16 -302 -125Z M-311 66 Q-232 4 -143 40 Q-214 13 -311 94Z M-292 151 Q-135 12 -77 121 Q-142 58 -292 151Z',silk,.85) +
      path('M-282 -93 Q-237 -41 -182 -41 Q-242 -27 -282 -93Z M-276 112 Q-187 14 -121 75 Q-176 42 -276 112Z M-267 -53 L-255 -9 L-259 -32Z','#d8f6be') +
      line('M-300 -168 Q-220 -140 -229 -61 M-303 13 Q-242 62 -144 11 M-276 155 Q-204 88 -161 101 M-273 165 Q-226 111 -166 105','#bfeaba',1.2) +
      path(diamond(-212,69,10)+diamond(-231,81,5)+diamond(-258,-102,7),'#ffdb89');
    const quills =
      path('M-267 -138 Q-181 9 -90 -87 Q-165 4 -267 -138Z M-245 -66 Q-203 6 -115 -37 Q-212 15 -245 -66Z M-202 -24 C-135 14 -139 90 -50 113 Q-133 100 -202 -24Z','#42d5ac') +
      path('M-232 -93 L-175 -43 L-201 -59Z M-233 -42 Q-165 7 -116 80 Q-167 4 -233 -42Z','#fce3a3') +
      line('M-249 -128 C-161 1 -131 -97 -44 -122 M-211 -76 Q-163 -43 -109 -84 M-192 6 Q-133 107 -69 119 M-152 72 Q-133 103 -103 114','#a6f8c5',1.15);
    return {
      rest: x => 46 - .00164*x*x,
      top: 'M-185 -27 C-116 -12 -88 -102 0 -102 C88 -102 116 -12 185 -27',
      bottom: 'M-185 -27 C-104 4 -114 76 0 112 C114 76 104 4 185 -27',
      ribbons: wing + group(wing,'scale(-1 1)') +
        path('M-31 121 Q0 129 0 162 Q0 129 31 121 L0 135Z M-28 -128 Q0 -125 0 -156 Q0 -125 28 -128 L0 -138Z','#ffe4aa'),
      lid:
        path('M-268 -116 C-164 27 -117 -106 0 -119 C117 -106 164 27 268 -116 C211 0 129 9 115 53 Q87 98 0 129 Q-87 98 -115 53 C-129 9 -211 0 -268 -116Z', ink) +
        quills + group(quills,'scale(-1 1)') +
        line('M-104 -69 Q0 -154 104 -69 M-105 69 Q-60 109 0 119 Q60 109 105 69','#ffda7c',1.5),
      shadow: 'M-183 -26 C-103 -9 -83 -101 0 -101 C83 -101 103 -9 183 -26 Q137 -15 89 -49 Q0 -119 -89 -49 Q-137 -15 -183 -26Z'
    };
  }

  function shutter({ink, silk, edge}) {
    const foil =
      path('M-310 -179 C-227 -61 -141 -192 51 -135 C-118 -160 -203 -39 -310 -104Z',silk) +
      path('M-310 -174 C-211 -71 -158 -184 42 -137 C-127 -169 -222 -32 -310 -148Z',ink) +
      path('M-310 -53 C-232 -8 -225 -29 -158 5 C-209 -12 -260 -3 -310 -16Z',ink) +
      path('M-310 2 C-247 -25 -180 19 -168 21 Q-246 -6 -310 46Z',silk) +
      path('M-310 8 C-251 -21 -213 7 -169 21 Q-260 -8 -310 27Z',ink) +
      path('M-310 120 C-228 -37 -152 43 -76 112 C-188 17 -241 46 -310 161Z',silk) +
      path('M-310 147 Q-206 -14 -109 92 Q-216 6 -310 172Z',ink) +
      line('M-301 -89 Q-238 -69 -191 -81 M-310 104 Q-242 1 -165 41 M-266 74 Q-203 12 -137 60 M-192 -122 Q-92 -172 19 -145','#666',1.2) +
      line('M-283 -97 Q-191 -77 -112 -124 M-305 19 Q-274 -10 -226 4 M-274 121 Q-232 68 -193 64','#fff',1.1) +
      path('M-251 -145 L-206 -133 L-225 -131Z M-196 88 L-159 89 L-141 102Z M-182 101 L-166 102 L-155 109Z','#777');
    const bevel =
      path('M-287 -129 C-186 -10 -87 -173 45 -111 Q-12 -129 -115 -86 Q-213 -43 -287 -129Z',silk) +
      path('M-245 -83 Q-184 -37 -123 -64 L-162 -53Z M25 -110 Q98 -102 171 30 L115 -40Z',edge) +
      path('M-293 -90 L-190 -40 L-219 -46Z M-147 -66 L-59 -101 L-124 -70Z M45 -95 L86 -73 L124 -17Z','#fff') +
      line('M-273 -116 C-163 -29 -82 -186 52 -119 L109 -76 M-222 -87 C-150 -55 -43 -152 43 -115 M72 -113 L101 -99 L172 -8','#555',1.4) +
      line('M-268 -102 Q-193 -36 -86 -94 M51 -100 Q88 -85 132 -19','#eee',1);
    return {
      rest: x => .23*x - 15*sin(x/65),
      top: 'M-201 -55 C-121 -21 -101 -98 -12 -99 C90 -100 115 25 201 55',
      bottom: 'M-201 -55 C-115 -25 -90 100 12 99 C101 98 121 21 201 55',
      ribbons: foil + group(foil,'rotate(180)'),
      lid: path('M-288 -127 C-175 -6 -104 -148 20 -115 C124 -88 129 17 288 127 C175 6 104 148 -20 115 C-124 88 -129 -17 -288 -127Z',ink) +
        path('M-271 -95 Q-177 -21 -89 -76 Q-171 -29 -200 -54 L-140 -10Z M271 95 Q177 21 89 76 Q171 29 200 54 L140 10Z',ink) +
        path('M-255 -81 Q-153 -52 -99 43 Q-165 -43 -255 -81Z M255 81 Q153 52 99 -43 Q165 43 255 81Z',ink) +
        bevel + group(bevel,'rotate(180)'),
      shadow: 'M-212 -58 C-121 -21 -101 -98 -12 -99 C90 -100 115 25 212 58 C114 44 74 -92 -12 -73 C-106 -52 -129 -18 -212 -58Z'
    };
  }

  function makeIris(v, g) {
    let seed = v.seed;
    function rand() {
      seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
      return seed / 4294967296;
    }
    const {id:cut, spark, deep} = v;
    let rim = '', border = '', striae = '', fine = '', rays = '', ribs = '', shine = '';
    // Нерівний зовнішній край та внутрішня межа пігменту.
    const tears = {flower:34, tide:46, dawn:67, eclipse:24, wings:36, shutter:48}[cut];
    for (let i = 0; i < tears; i++) {
      const a = (i + rand() * .55) * tau / tears;
      const r = 91 + 2.8*sin(v.count*a) + rand()*4;
      const tip = r + (cut === 'dawn' ? 4 : rand()*11-5);
      rim += (i ? 'L' : 'M') + point(a, r);
      rim += cut === 'tide' ? 'Q'+point(a+.04,tip+4)+' '+point(a+.065,r) : 'L'+point(a+2/tears,tip);
      border += (i ? 'L' : 'M') + point(a, r-6-rand()*5) + 'L' + point(a+.035, r-5);
    }
    if (cut === 'shutter') {
      // Кожна пластина повертається навколо власної осі біля краю райдужки.
      for (let i = 0; i < v.count; i++) {
        let scratches = '';
        for (let j = 0; j < 8; j++) {
          const x = round(28 + rand()*27), y = round(19 - x*.35 - rand()*11);
          scratches += 'M'+x+' '+y+'l'+round(6+rand()*8)+' -12';
        }
        const blade = path('M24 11 L56 -59 Q80 -36 81 -2 L9 25Z',g.vein) +
          path('M24 11 L56 -59 L47 -17 L9 25Z','#000') +
          path('M24 11 L56 -59 L33 -2Z M47 -17 L81 -2 L63 -7Z',g.edge) +
          line(scratches,'#fff',.65,.28) +
          layer('glint'+i,path('M9 25 L47 -17 L64 -9Z M47 -17 L56 -59 L58 -38Z','#fff'));
        rays += group(layer('blade'+i,blade),'rotate('+i*45+')');
      }
      return path(rim+'Z',g.edge) + path(border+'Z',g.iris) +
        layer('rays',rays) + layer('shimmer',line('M-79 -19 Q-72 -69 -21 -79 M79 19 Q72 69 21 79','#fff',1.3)) +
        layer('star',path(disc(36),g.iris,.48) + group(path(disc(72),g.halo),'scale(.59)') + path(v.star,'#fff'));
    }
    for (let i = 0; i < v.count; i++) {
      const a = tau*i/v.count, step = tau/v.count;
      const p = (s,r) => point(a + step*s,r);
      const r = 77 + rand()*12, inner = 14 + rand()*13;
      let leaf, light, edge;
      if (cut === 'flower') {
        leaf = 'M'+p(0,inner)+'C'+p(-.06,48)+' '+p(-.6,48)+' '+p(-.38,r-8)+
          'L'+p(-.34,r)+'Q'+p(.55,r+9)+' '+p(.48,r-6)+'C'+p(.32,48)+' '+p(.12,51)+' '+p(0,inner)+'Z';
        light = 'M'+p(.06,inner)+'Q'+p(.42,41)+' '+p(.47,r-4)+'Q'+p(.26,48)+' '+p(.06,inner)+'Z';
        edge = 'M'+p(.04,11)+'Q'+p(-.11,36)+' '+p(-.36,r-3)+'L'+p(-.26,47)+'Z';
      } else if (cut === 'tide') {
        leaf = 'M'+p(0,14)+'C'+p(.1,48)+' '+p(.7,84)+' '+p(2,r)+'Q'+p(1,96)+' '+p(.27,64)+'Q'+p(-.28,36)+' '+p(0,14)+'Z';
        light = 'M'+p(.2,28)+'Q'+p(.65,r)+' '+p(2,r)+'Q'+p(1.1,68)+' '+p(.2,28)+'Z';
        edge = 'M'+p(.05,16)+'Q'+p(.54,64)+' '+p(1.1,65)+'Q'+p(.75,51)+' '+p(.05,16)+'Z';
      } else if (cut === 'dawn') {
        leaf = 'M'+p(0,13)+'L'+p(-.4,r-6)+'L'+p(.27,r+5)+'L'+p(.38,r-7)+'Z';
        light = 'M'+p(.25,20)+'L'+p(.35,r* .82)+'L'+p(.58,r+2)+'Z';
        edge = 'M'+p(-.1,36)+'L'+p(0,r-9)+'L'+p(.1,42)+'Z';
      } else if (cut === 'eclipse') {
        leaf = 'M'+p(0,inner)+'L'+p(-.38,48)+'L'+p(.2,r)+'L'+p(.67,68)+'L'+p(.39,52)+'Z';
        light = 'M'+p(.2,inner)+'L'+p(.5,62)+'L'+p(.83,46)+'Z';
        edge = 'M'+p(.2,r)+'L'+p(-.38,48)+'L'+p(-.1,55)+'Z';
      } else {
        leaf = 'M'+p(0,inner)+'Q'+p(-.85,57)+' '+p(0,r+4)+'Q'+p(.88,65)+' '+p(0,inner)+'Z';
        light = 'M'+p(-.06,inner)+'Q'+p(-.79,57)+' '+p(0,r)+'L'+p(-.15,55)+'Z';
        edge = 'M'+p(.06,inner)+'Q'+p(.58,53)+' '+p(0,r-3)+'L'+p(.22,54)+'Z';
      }
      rays += path(leaf, i%3 ? g.vein : deep, round(.69+.31*rand()));
      ribs += path(light, i%4 ? spark : v.hot, round(.36+.62*rand()));
      shine += edge;
      for (let j=0; j<5; j++) {
        const s = rand(), length = rand()*34+38;
        const bend = cut==='tide' ? .94 : .12;
        striae += 'M'+p(s,inner+rand()*20)+'Q'+p(s+bend*.17,46)+' '+p(s+bend,length);
        fine += 'M'+p(s+bend,88)+'L'+p(s+bend*.5, length)+'L'+p(s+bend+.044,85)+'Z';
      }
    }
    let facets = '';
    if (cut === 'flower') {
      // Тінь у складці відділяє внутрішні пелюстки від зовнішніх.
      for (let i = 0; i < 11; i++) {
        const a = i*tau/11+.18, r = 47 + rand()*21;
        const petal = 'M'+point(a,13)+'Q'+point(a-.49,34)+' '+point(a,r)+
          'Q'+point(a+.49,36)+' '+point(a,13)+'Z';
        facets += path(petal,deep) + path('M'+point(a,14)+'Q'+point(a-.38,35)+' '+point(a,r-6)+
          'Q'+point(a+.33,33)+' '+point(a,14)+'Z',g.vein);
      }
    }
    if (cut === 'eclipse') {
      for (let i=0; i<3; i++) {
        const r=52+i*10;
        facets += line(`M-${r} 0 A${r} ${r} 0 1 1 0 ${r}`, i===1 ? spark : deep, i===1 ? 1.7 : 4);
      }
    }
    const glint = path('M-76 -38 Q-60 -72 -30 -78 L-47 -63 L-42 -64 L-61 -49 L-63 -52Z M-28 -77 L-13 -80 L-28 -67Z M-33 -69 L-41 -54 L-38 -65Z M66 20 Q62 47 43 59 L58 42Z','#fff',.24) +
      path('M-68 -48 Q-62 -62 -43 -66 L-56 -54Z M-36 -68 L-29 -70 L-34 -64Z','#fff',.68) +
      path(diamond(51,-36,7)+diamond(58,-23,2.8)+diamond(62,-16,1.7)+diamond(-50,34,2.2),v.hot,.9);
    return path(rim+'Z',g.edge) + path(border+'Z',g.iris) +
      layer('rays', rays + line(striae,deep,.8,.52) + path(fine,spark,.33) +
        layer('shimmer',ribs + path(shine,v.hot,.66)) + facets) +
      group(glint,'rotate('+ (v.seed%70-35) +')') +
      layer('star',path(disc(72),g.halo) + path(v.star,'#fff'));
  }

  const variants = [
    {
      id:'flower', name:'Жар-квіт', idea:'З темних пелюсток виривається біла зоря, а кутики ока тліють, мов жар.',
      art:flower, motion:0, seed:482, count:13, accent:'#b41c37', deep:'#270616', rim:'#d9203d', spark:'#f52945', hot:'#ffb7ad',
      bg:'0:9b1a36 43:480d24 78:20091a 100:0e0711',
      white:'0:781129 23:e06165 53:ffe0d0 85:ffb8b0 100:fff4dd',
      ink:'0:160919 35:080611 62:390917 87:090711 100:5c0c20',
      iris:'0:fff1ef 22:ff536b 48:bd0c24 72:42091c 100:130410',
      vein:'0:ffe0ea 24:ff2141 43:a50621 66:380614 87:180614 100:58071d', light:'ff2450',
      star:'M-1 -33 Q3 -10 9 -11 L21 -21 L12 -5 L38 -1 L12 4 L21 16 L7 10 L-2 31 L-6 11 L-20 20 L-13 4 L-35 0 L-10 -5 L-17 -18 L-5 -10Z'
    },
    {
      id:'tide', name:'Приплив', idea:'Блакитний вир закручує світло, а за повіками біжать теплі хвилі.',
      art:tide, motion:1, seed:792, count:10, accent:'#086abd', deep:'#10243f', rim:'#0f7ad1', spark:'#7cc5ee', hot:'#ffc3a2',
      bg:'0:ffffff 55:e6f8ff 100:afe1fa',
      white:'0:76bce9 31:e1f5ff 57:ffffff 90:fff6ec 100:ffc3a2',
      ink:'0:0f7ad1 28:10243f 62:10243f 94:0f7ad1 100:10243f',
      iris:'0:ffffff 23:75efff 48:009fdf 84:0f7ad1 100:10243f',
      vein:'0:7cc5ee 23:0f7ad1 62:10243f 100:063e8d', light:'40dfff',
      star:'M10 -55 C5 -14 11 -4 48 9 C8 3 3 10 -10 55 C-6 11 -12 3 -48 -9 C-10 -5 -3 -11 10 -55Z'
    },
    {
      id:'dawn', name:'Світанок', idea:'Коралове сонце сходить над хвилями й розсипає промені віялом.',
      art:dawn, motion:2, seed:692, count:24, accent:'#b14421', deep:'#8c2832', rim:'#f0795a', spark:'#ffd199', hot:'#fff2c7',
      bg:'0:fffdf2 49:fff0db 83:ffe2cf 100:ffc3a2',
      white:'0:7cc5ee 28:bce7fa 60:f7fcff 87:fff2db 100:ffa982',
      ink:'0:0f7ad1 32:10243f 78:10243f 100:0f7ad1',
      iris:'0:ffffff 22:ffe28e 62:ff9b50 84:f0795a 100:cf3e38',
      vein:'0:ffce87 47:ee5639 84:b33737 100:792233', light:'ffb336',
      star:'M0 -52 L6 -10 L24 -20 L12 -5 L84 0 L12 5 L25 20 L6 10 L0 49 L-6 10 L-25 20 L-12 5 L-84 0 L-12 -5 L-24 -20 L-6 -10Z'
    },
    {
      id:'eclipse', name:'Затемнення', idea:'Зламані кільця обертаються за вузькими повіками, а золота орбіта перетинає око.',
      art:eclipse, motion:3, seed:261, count:16, accent:'#7547ac', deep:'#150d38', rim:'#b98afa', spark:'#aa75ff', hot:'#ffdc94',
      bg:'0:7449ae 58:2e1b54 100:0e0a23',
      white:'0:120d36 25:523a8c 54:d2b6ff 73:ffebeb 100:9961df',
      ink:'0:492783 33:0b081e 68:0b0823 100:553286',
      iris:'0:ffffff 23:c9a9ff 51:442480 80:100925 100:8755da',
      vein:'0:bb86ff 33:2a1542 68:0d0629 100:7443c5', light:'ae72ff',
      star:'M-9 -53 L4 -11 L20 -28 L12 -6 L36 -6 L12 2 L29 18 L8 9 L9 53 L-4 11 L-20 28 L-12 6 L-36 6 L-12 -2 L-29 -18 L-8 -9Z'
    },
    {
      id:'wings', name:'Крила', idea:'Смарагдові пера розходяться від зорі, а кінці повік злітають угору.',
      art:wings, motion:4, seed:391, count:12, accent:'#007360', deep:'#062f35', rim:'#3cdfaa', spark:'#51ebb0', hot:'#ffeb99',
      bg:'0:218679 52:0a4946 100:062429',
      white:'0:137363 31:88e3bc 53:f8ffde 91:b6f4d7 100:4ec7ae',
      ink:'0:0c4747 24:05272e 54:02151f 88:062631 100:0c5048',
      iris:'0:faffda 22:a2ff99 56:12c389 82:03826c 100:00242f',
      vein:'0:8df280 42:035e58 68:04343e 100:006657', light:'92ff96',
      star:'M0 -68 Q5 -16 12 -13 L26 -22 L14 -5 L38 0 L14 5 L26 22 L12 13 Q5 16 0 68 Q-5 16 -12 13 L-26 22 L-14 5 L-38 0 L-14 -5 L-26 -22 L-12 -13 Q-5 -16 0 -68Z'
    },
    {
      id:'shutter', name:'Діафрагма', idea:'Вісім срібних пластин розступаються навколо зорі, і по них пробігає відблиск.',
      art:shutter, motion:5, seed:163, count:8, accent:'#171717', deep:'#000000', rim:'#555555', spark:'#eeeeee', hot:'#ffffff',
      bg:'0:bdbdbd 50:e2e2e2 88:ffffff 100:f7f7f7',
      darkBg:'0:666666 50:383838 88:171717 100:080808',
      white:'0:636363 35:ededed 52:ffffff 80:d9d9d9 100:898989',
      ink:'0:000000 19:353535 30:000000 68:000000 82:393939 100:000000',
      iris:'0:333333 27:000000 65:171717 90:000000 100:515151',
      vein:'0:000000 27:161616 54:555555 72:cfcfcf 76:929292 99:101010', light:'aaaaaa',
      star:'M0 -46 L5 -11 L21 -19 L11 -5 L61 0 L11 5 L21 19 L5 11 L0 46 L-5 11 L-21 19 L-11 5 L-61 0 L-11 -5 L-21 -19 L-5 -11Z'
    }
  ];

  // Силуети меню та трея мають власні пропорції й товщину повік.
  const icons = {
    flower: [
      'M0 23C11 20 8 5 24 8Q35 11 40 5C31 19 31 36 13 30Z',
      'M5 22Q14 7 23 11L34 11Q26 37 5 22Z',
      'M0 10Q4 1 11 3L16 2Q11 19 0 10Z','M2 9Q7 4 13 5Q9 15 2 9Z',
      'M2 18Q8 5 20 6Q10 6 2 18M9 31Q27 39 35 18Q26 41 9 31', '#ae0d30','#ff7984'
    ],
    tide: [
      'M0 10Q6 14 12 9Q21 3 30 12Q35 17 40 16Q34 20 29 28Q19 39 9 27Z',
      'M5 15Q18 3 33 18Q20 41 5 15Z',
      'M0 4Q4 5 6 3Q10 1 16 7Q8 21 0 4Z','M3 6Q8 3 13 7Q8 15 3 6Z',
      'M0 8Q4 12 13 6Q5 10 0 8M4 24Q11 38 21 35Q8 39 4 24', '#0f7ad1','#ffc3a2'
    ],
    dawn: [
      'M0 22C8 22 8 7 20 7S32 22 40 22Q20 42 0 22Z',
      'M5 21Q20 0 35 21Q20 35 5 21Z',
      'M0 9C3 8 3 3 8 3S13 8 16 9Q8 18 0 9Z','M2 9Q8 1 14 9Q8 14 2 9Z',
      'M6 14Q20 -4 34 14Q20 0 6 14M8 30Q20 34 32 30Q20 37 8 30', '#e65231','#fb9967'
    ],
    eclipse: [
      'M0 28L10 14Q13 10 23 11L40 9L29 24Q25 30 15 28Z',
      'M6 24Q13 11 34 13Q25 29 6 24Z',
      'M0 12L5 5L16 3L11 11Z','M3 10L6 6L13 5L10 9Z',
      'M2 21C11 6 41 3 36 12C39 4 11 9 2 21M3 26C-2 37 30 32 38 17C30 34 -4 40 3 26', '#6537b6','#d4afff'
    ],
    wings: [
      'M0 6Q6 15 12 11Q20 5 28 11Q34 15 40 6Q35 27 20 34Q5 27 0 6Z',
      'M5 15Q10 17 15 13Q20 10 25 13Q30 17 35 15Q20 43 5 15Z',
      'M0 3Q2 6 5 4Q8 2 11 4Q14 6 16 3Q14 11 8 14Q2 11 0 3Z','M2 6Q8 4 14 6Q8 16 2 6Z',
      'M0 14Q4 26 14 33Q3 28 0 14M40 14Q36 26 26 33Q37 28 40 14', '#007864','#71edbc'
    ],
    shutter: [
      'M0 8C10 17 14 2 25 10C31 14 32 21 40 32C30 23 26 38 15 30C9 26 8 19 0 8Z',
      'M6 14Q20 3 28 18L34 26Q20 37 12 22Z',
      'M0 2Q10 1 13 7L16 14Q6 15 3 9Z','M3 4Q10 3 13 12Q6 13 3 4Z',
      'M0 5Q6 9 15 5L8 9Z M40 35Q34 31 25 35L32 31Z','#000','#eee'
    ]
  };

  function small(svg, v, size, dark) {
    const [menu, white, tray, slit, tail, color, glow] = icons[v.id];
    const large = size > 24;
    const ink = dark ? '#f4faff' : '#10243f';
    svg.setAttribute('viewBox',large ? '-20 -20 40 40' : '-8 -8 16 16');
    if (v.id === 'shutter') {
      const outline = dark ? '#fff' : '#000';
      const face = path(large ? menu : tray,outline) + path(large ? white : slit,dark ? '#777' : '#fff');
      const iris = path('M-8 -3L-3 -8H3L8 -3V3L3 8H-3L-8 3Z',color) +
        (large ? path('M-7 0L-3 -7L-4 -2L1 -7L7 -2L2 -3L7 1L3 7L4 2L-1 7L-7 2L-2 3Z','#888') : '') +
        path('M0 -7L2.3 -2.3L7 0L2.3 2.3L0 7L-2.3 2.3L-7 0L-2.3 -2.3Z','#fff');
      const detail = (size > 16 ? path(tail,outline) : '') + group(iris,'translate(20 20)');
      svg.innerHTML = layer('icon',group(face,large ? 'translate(-20 -20)' : 'translate(-8 -8)') +
        group(detail,large ? 'translate(-20 -20)' : 'scale(.4) translate(-20 -20)'));
      return;
    }
    const face = path(large ? menu : tray,ink) + path(large ? white : slit,dark ? '#162337' : '#fff');
    let pupil = path(disc(large ? 8 : 3.1), color);
    if (large) {
      pupil += path('M-8 1L-6 -5L-4 -5L0 -9L4 -6L7 -5L9 1L5 6L0 9L-5 6Z',color) +
        path('M-7 0L-2 -2L-4 -6L0 -2L4 -6L2 -1L7 1L2 2L0 7L-2 2Z',glow);
    }
    if (size === 24) {
      pupil += line('M-2.8 0A2.8 2.8 0 0 1 2 -2',glow,.7) +
        group(path(tail,dark ? glow : color),'scale(.4) translate(-20 -20)');
    }
    const star = large || size === 24 ? group(path(v.star,'white'),large ? 'scale(.126)' : 'scale(.068)') :
      path('M0 -2.5L.7 -.7L2.3 0L.7 .7L0 2.5L-.7 .7L-2.3 0L-.7 -.7Z','#fff');
    const offset = large ? 'translate(-20 -20)' : 'translate(-8 -8)';
    svg.innerHTML = layer('icon',group(face + (large ? path(tail,dark ? glow : color) : ''),offset) + pupil + star);
  }

  function splash(svg,v,dark) {
    const g = paints(v,dark);
    const a = v.art(g);
    svg.setAttribute('viewBox','-300 -175 600 350');
    // Тло з отвором закриває райдужку. Під час кліпання вона лишається круглою.
    const frame = 'M-300 -175H300V175H-300Z';
    svg.innerHTML = g.defs + path(frame,g.white) + layer('iris',makeIris(v,g)) +
      layer('lids',layer('shadow',path(a.shadow,v.deep,.21)) + layer('cover',path(frame,g.bg)) +
      layer('ribbons',a.ribbons) + layer('lid',a.lid) +
      layer('edge',line(a.top,g.ink,3.5)+line(a.bottom,g.ink,2.2))) + (a.front || '');
    const cover = svg.querySelector('[data-layer=cover] path');
    const lid = svg.querySelector('[data-layer=lid] path');
    const edges = svg.querySelector('[data-layer=edge]').children;
    const strokes = [...svg.querySelectorAll('[data-layer=lid] path, [data-layer=shadow] path')];
    cover.setAttribute('fill-rule','evenodd');
    lid.setAttribute('fill-rule','evenodd');

    // Коли око заплющене, обидві повіки сходяться на спільній дузі.
    const pair = /(-?\d+) (-?\d+)/g;
    const closed = Array.from(a.top.matchAll(pair), m => Number(m[1]));
    // Сталі частини контуру й хід кожної точки рахуємо лише раз.
    function contour(d, edge = false) {
      const parts = [], from = [], delta = [];
      let pos = 0, i = 0;
      for (const m of d.matchAll(pair)) {
        const x = +m[1], y = +m[2];
        const cx = edge ? closed[i++] : x;
        const cy = edge ? a.rest(cx) : a.rest(x)+.105*y;
        let prefix = d.slice(pos,m.index);
        if (cx !== x) {
          parts.push(prefix);
          from.push(cx);
          delta.push(x-cx);
          prefix = '';
        } else prefix += x;
        parts.push(prefix+' ');
        from.push(cy);
        delta.push(y-cy);
        pos = m.index+m[0].length;
      }
      const end = d.slice(pos);
      return amount => {
        if (amount === 1) return d;
        let result = '';
        for (let j=0; j<parts.length; j++) {
          result += parts[j] + Math.round((from[j]+delta[j]*amount)*10000)/10000;
        }
        return result + end;
      };
    }
    const upper = contour(a.top,true), lower = contour(a.bottom,true);
    const contours = strokes.map(node => contour(node.getAttribute('d')));
    return (amount, following) => {
      const top = upper(amount), bottom = lower(amount);
      const hole = top+'Z'+bottom+'Z';
      edges[0].setAttribute('d',top);
      edges[1].setAttribute('d',bottom);
      // Під час руху залишаємо запас тла за краями кадру.
      cover.setAttribute('d',(following ? 'M-304 -179H304V179H-304Z' : frame)+hole);
      for (let i=0; i<strokes.length; i++) {
        const node = strokes[i], d = contours[i](amount);
        node.setAttribute('d', node === lid ? d+hole : d);
      }
    };
  }

  const moods = [
    {lift:.39, first:9.1, period:10.7, speed:36, twist:(t,p) => 3*sin(p*.65), turn:(t,p) => -4*sin(p)},
    {lift:.32, first:7.4, period:12, speed:25, twist:t => t*5, turn:t => -t*3},
    {lift:.28, first:6.5, period:13.3, speed:28, twist:(t,p) => 1.4*sin(p)},
    {lift:.42, first:10.8, period:14.6, speed:40, twist:t => -t*3, turn:t => t*4},
    {lift:.35, first:5.9, period:15.9, speed:32, twist:(t,p) => 5*sin(p*.7)},
    {lift:.46, first:8.2, period:17.2, speed:42}
  ];

  function ease(x) {
    x = clamp(x);
    return x*x*(3-2*x);
  }

  function blink(time, mood, i) {
    const t = time-mood.first;
    if (t < 0) return 0;
    const cycle = Math.floor(t/mood.period);
    let local = t-cycle*mood.period;
    if (local >= .36 && (cycle+i)%4 === 2) local -= .36;
    if (local >= .25) return 0;
    return local < .09 ? ease(local/.09) : 1-ease((local-.09)/.16);
  }

  const cache = new WeakMap();
  function draw(svg, v, {size=480, open=1, time=0, gazeX=0, gazeY=0, dark=false}={}) {
    const mini = size <= 40;
    let state = cache.get(svg);
    if (!state || state.v !== v || state.size !== size || state.dark !== dark) {
      svg.setAttribute('width',size);
      svg.setAttribute('height',mini ? size : size*350/600);
      const cover = mini ? small(svg,v,size,dark) : splash(svg,v,dark);
      const layers = {};
      for (const node of svg.querySelectorAll('[data-layer]')) layers[node.dataset.layer] = node;
      state = {v,size,dark,layers,cover};
      if (v.id === 'shutter' && !mini) {
        state.blades = Array.from({length:v.count}, (_,j) => ({
          blade:layers['blade'+j], glint:layers['glint'+j], offset:j*tau/v.count
        }));
      }
      cache.set(svg,state);
    }
    const el = state.layers;
    if (reduced.matches) time = gazeX = gazeY = 0;
    const i = v.motion, mood = moods[i];
    const phase = time*(1.34+i*.16);
    // Два підйоми з короткою затримкою, потім повіка трохи опускається.
    const lift = open >= .82 ? 1 : mood.lift*ease(open/.35) +
      (1.014-mood.lift)*ease((open-.32)/.4) - .014*ease((open-.72)/.1);
    const amount = open === 1 ? 1-blink(time,mood,i) : lift;
    const following = time !== 0 || gazeX !== 0 || gazeY !== 0;
    const moved = state.amount !== amount;
    if (!mini && (moved || state.following !== following)) {
      state.cover(amount,following);
      state.following = following;
    }
    if (moved) {
      state.amount = amount;
      if (mini) {
        el.icon.setAttribute('transform', 'scale(1 '+(.11+.89*amount)+')');
      } else {
        if (v.id === 'shutter') el.edge.setAttribute('opacity',clamp(amount*4));
        el.ribbons.setAttribute('transform','scale(1 '+(.76+.24*amount)+')');
        const opacity = clamp(amount*10);
        if (opacity !== state.opacity) el.iris.setAttribute('opacity',opacity);
        state.opacity = opacity;
        el.shadow.setAttribute('opacity',clamp(amount));
      }
    }
    if (mini) return;
    const ticking = time !== state.time;
    const shifted = ticking || gazeX !== state.gazeX || gazeY !== state.gazeY;
    if (shifted) {
      const x = (clamp((gazeX+1)/2)*2-1)*10 + .52*sin(phase*.83);
      const y = (clamp((gazeY+1)/2)*2-1)*6 + .33*sin(phase*1.19);
      const breath = 1+.024*sin(phase);
      el.iris.setAttribute('transform',`translate(${x} ${y}) scale(${breath})`);
      el.lids.setAttribute('transform',`translate(${x*.1} ${y*.34})`);
      state.gazeX = gazeX;
      state.gazeY = gazeY;
    }
    if (state.blades && (ticking || moved)) {
      const hinge = `rotate(${11*(1-amount) + 3*sin(time*1.5)} 78 0)`;
      for (const {blade,glint,offset} of state.blades) {
        blade.setAttribute('transform',hinge);
        if (ticking) glint.setAttribute('opacity',.08+.72*Math.pow(.5+.5*cos(time*1.1-offset),6));
      }
    }
    if (ticking) {
      if (mood.twist) el.rays.setAttribute('transform',`rotate(${mood.twist(time,phase)})`);
      el.shimmer.setAttribute('opacity',.71+.28*sin(phase*1.35));
    }
    if (ticking || state.open !== open) {
      const flare = reduced.matches ? 0 : ease((open-.82)/.04)*(1-ease((open-.86)/.14));
      const sizeStar = .52+.48*ease((open-.6)/.22)+.59*flare+.04*sin(phase*2);
      const turns = mood.turn ? mood.turn(time,phase) : 0;
      const tall = 1+(i===4 ? .18 : i===2 ? -.09 : 0)*sin(phase);
      el.star.setAttribute('transform',`rotate(${turns}) scale(${sizeStar} ${sizeStar*tall})`);
    }
    state.time = time;
    state.open = open;
  }

  window.EYES = variants.map(v => ({
    id:v.id, name:v.name, idea:v.idea, draw:(svg, options) => draw(svg,v,options)
  }));

  const template = document.querySelector('template#variant');
  if (!template) return;
  const svgNS = 'http://www.w3.org/2000/svg';
  const panels = window.EYES.map((eye,i) => {
    const panel = template.content.firstElementChild.cloneNode(true);
    panel.id = eye.id;
    panel.style.setProperty('--accent',variants[i].accent);
    const number = '0'+(i+1);
    panel.querySelector('h2 span').textContent = number;
    panel.querySelector('h2').append(eye.name);
    panel.querySelector('p').textContent = eye.idea;
    const splash = panel.querySelector('.splash');
    splash.setAttribute('aria-label',eye.name);
    const slider = panel.querySelector('input');
    const output = panel.querySelector('label span');
    const button = panel.querySelector('button');
    const link = document.createElement('a');
    link.href = '#'+eye.id;
    link.title = eye.name;
    link.setAttribute('aria-label',number+' '+eye.name);
    document.querySelector('nav').append(link);
    function icon(size,dark) {
      const svg = document.createElementNS(svgNS,'svg');
      svg.setAttribute('aria-hidden','true');
      eye.draw(svg,{size,dark});
      return svg;
    }
    link.append(icon(32,false),number);
    panel.querySelectorAll('.samples > div').forEach((tile,index) => {
      for (const size of [40,24,16]) {
        const figure = document.createElement('figure');
        const caption = document.createElement('figcaption');
        caption.textContent = size+' px';
        figure.append(icon(size,index===1),caption);
        tile.append(figure);
      }
    });
    document.querySelector('main').append(panel);
    const mood = moods[variants[i].motion];
    let start = null, epoch = performance.now(), time = 0;
    let progress, percent, box, visible, nextShift = 0;
    let gx = 0, gy = 0, targetX = 0, targetY = 0;
    function setProgress(p) {
      if (progress === p) return;
      progress = p;
      slider.value = 100*p;
      slider.style.setProperty('--progress',100*p+'%');
      const whole = Math.round(100*p);
      if (percent !== whole) output.textContent = whole+'%';
      percent = whole;
    }
    function render() {
      eye.draw(splash,{time,open:progress,gazeX:gx,gazeY:gy});
    }
    slider.oninput = () => {
      start = null;
      setProgress(slider.valueAsNumber/100);
      render();
    };
    button.onclick = () => {
      time = 0;
      epoch = performance.now();
      start = reduced.matches ? null : epoch;
      setProgress(start === null ? 1 : 0);
      render();
    };
    setProgress(1);
    render();
    reduced.addEventListener('change', () => {
      if (start !== null) setProgress(1);
      start = null;
      gx = gy = targetX = targetY = nextShift = time = 0;
      epoch = performance.now();
      render();
    });
    return {
      measure() {
        box = splash.getBoundingClientRect();
        visible = box.bottom > 0 && box.top < innerHeight;
      },
      update(now,dt,cursor) {
        if (!visible) return;
        if (start !== null) {
          setProgress(clamp((now-start-160)/2600));
          if (progress===1) start = null;
        }
        time = Math.max(0,(now-epoch)/1000);
        // Погляд затримується на цілі навіть під час руху вказівника.
        if (now >= nextShift) {
          const x = cursor ? 2*clamp((cursor.clientX-box.left)/box.width)-1 : 0;
          const y = cursor ? 2*clamp((cursor.clientY-box.top)/box.height)-1 : 0;
          if (Math.abs(x-targetX)+Math.abs(y-targetY) > .065 || (!cursor && (targetX || targetY))) {
            targetX = x;
            targetY = y;
            nextShift = now + 145 + 3000/mood.speed;
          }
        }
        const follow = 1-Math.exp(-mood.speed*dt);
        gx += (targetX-gx)*follow;
        gy += (targetY-gy)*follow;
        render();
      }
    };
  });

  let last = performance.now(), cursor = null, measure = true, request;
  document.addEventListener('pointermove',event => { cursor = event; });
  document.addEventListener('pointerleave',() => { cursor = null; });
  window.addEventListener('scroll',() => { measure = true; });
  window.addEventListener('resize',() => { measure = true; });
  function frame(now) {
    if (reduced.matches) return;
    if (measure) {
      for (const panel of panels) panel.measure();
      measure = false;
    }
    const dt = Math.max(0,(now-last)/1000);
    last = now;
    for (const panel of panels) panel.update(now,dt,cursor);
    request = requestAnimationFrame(frame);
  }
  reduced.addEventListener('change', () => {
    cancelAnimationFrame(request);
    last = performance.now();
    if (!reduced.matches) request = requestAnimationFrame(frame);
  });
  if (!reduced.matches) request = requestAnimationFrame(frame);
})();
