# Two-dimensional acoustic wave

求解常密度、常速度的标量方程 $u_{tt}=v^2(u_{xx}+u_{zz})+f$。数组使用 `[z, x]` 顺序，空间单位为米，时间单位为秒，速度单位为米每秒。初始位移及离散初始速度取零。

## Spatial Discretization

内点的二阶中心差分为

$$
D_x^2u_{j,i}=\frac{u_{j,i+1}-2u_{j,i}+u_{j,i-1}}{\Delta x^2},\qquad
D_z^2u_{j,i}=\frac{u_{j+1,i}-2u_{j,i}+u_{j-1,i}}{\Delta z^2}.
$$

对于足够光滑的波场，空间截断误差为 $O(\Delta x^2+\Delta z^2)$。四条边界始终为零，即齐次 Dirichlet 条件；它会产生边界反射，不是吸收边界。

## Time Stepping

$$
u^{n+1}_{j,i}=2u^n_{j,i}-u^{n-1}_{j,i}+\Delta t^2\left(v^2(D_x^2+D_z^2)u^n_{j,i}+f^n_{j,i}\right).
$$

当前实现取 $u^0=u^{-1}=0$。源加在最接近给定米制坐标的内点上，其他网格点的源项为零。时间信号为 $a(1-2q^2)e^{-q^2}$，其中 $q=\pi f_0(t-1.5/f_0)$；$a$ 是方程右端的离散源幅值，不隐含网格面积归一化。

## Stability

运行前检查 $v\Delta t\sqrt{\Delta x^{-2}+\Delta z^{-2}}\leq1$。该 CFL 条件是此格式的稳定性要求，并不证明某次运行的科学正确性。

## Validation

数值测试检查二次多项式的离散拉普拉斯、解析模态收敛趋势、零源和边界条件。单次运行中的有限值和 CFL 检查与模块测试分开记录。
