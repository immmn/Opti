# Колба: де стоїть і де в ній вода. Спільне для Blender (water.py) і складання шарів (bake.py, split.py); у програмі — water.rs.
import numpy as np
K = 52; AT = (21.4, -2.475); RAD, LOW, TOP, LEVEL = .84, .86, 4.95, 4.35; INNER = RAD-.07  # вісь, радіус скла, низ, верх, рівень води
SWAY = .16  # на стільки рівень хитається щонайбільше
def front(X, z):
    # Рядок, де ближній край води на висоті z; X — стовпчики від початку сцени
    u = np.clip((X-(AT[0]-AT[1])*.70710678*K)/(INNER*K), -1, 1); return ((AT[0]+AT[1])*.40824829-z*.81649658)*K+INNER*.57735*K*np.sqrt(1-u*u)
def grid(b, shape): Y, X = np.mgrid[0:shape[0], 0:shape[1]]; return X+.5+b[0], Y+.5+b[1]
def wet(b, shape):
    # Частка точки, що завжди під водою: вище поверхню малює програма
    X, Y = grid(b, shape); return np.clip(Y-front(X, LEVEL-SWAY)+.5, 0, 1)
def zone(b, shape):
    # Де поверхня буває: від дальнього краю найвищої хвилі до ближнього краю найнижчої
    X, Y = grid(b, shape); far = 2*((AT[0]+AT[1])*.40824829-(LEVEL+SWAY)*.81649658)*K-front(X, LEVEL+SWAY); side = np.abs(X-(AT[0]-AT[1])*.70710678*K) < INNER*K+2
    return (side & (Y > far-3) & (Y < front(X, LEVEL-SWAY)+10)).astype(float)
