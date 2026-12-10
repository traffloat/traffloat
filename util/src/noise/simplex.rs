// Lifted from https://github.com/Razaekel/noise-rs,
// dual licensed under MIT and Apache 2.0 licenses.
// Modified to convert f64 to f32.

#![allow(clippy::pedantic, reason = "not gonna modify lifted code")]
#![allow(
    clippy::excessive_precision,
    reason = "copied from f64 directly, preserving original code"
)]

use std::f32::consts::FRAC_1_SQRT_2;
use std::{array, fmt};

use bevy::math::{IVec2, IVec3, IVec4, U8Vec4, Vec2, Vec3, Vec4};
use num_traits::{Float, NumCast};
use rand::distr::{Distribution, StandardUniform};
use rand::seq::SliceRandom;
use rand::{Rng, RngExt, SeedableRng};
use rand_xorshift::XorShiftRng;

const TABLE_SIZE: usize = 256;

pub trait NoiseHasher: Send + Sync {
    fn hash(&self, to_hash: &[i32]) -> usize;
}

/// A seed table, required by all noise functions.
///
/// Table creation is expensive, so in most circumstances you'll only want to
/// create one of these per generator.
#[derive(Copy, Clone)]
pub struct PermutationTable {
    values: [u8; TABLE_SIZE],
}

impl Default for PermutationTable {
    fn default() -> Self { Self::new(0) }
}

impl Distribution<PermutationTable> for StandardUniform {
    /// Generates a PermutationTable using a random seed.
    fn sample<R: Rng + ?Sized>(&self, rng: &mut R) -> PermutationTable {
        let mut perm_table = PermutationTable { values: array::from_fn(|x| x as u8) };
        perm_table.values.shuffle(rng);

        perm_table
    }
}

impl PermutationTable {
    /// Deterministically generates a new permutation table based on a `u32` seed value.
    ///
    /// Internally this uses a `XorShiftRng`, but we don't really need to worry
    /// about cryptographic security when working with procedural noise.
    pub fn new(seed: u32) -> Self {
        let mut real = [0; 16];
        real[0] = 1;
        for i in 1..4 {
            real[i * 4] = seed as u8;
            real[(i * 4) + 1] = (seed >> 8) as u8;
            real[(i * 4) + 2] = (seed >> 16) as u8;
            real[(i * 4) + 3] = (seed >> 24) as u8;
        }
        let mut rng: XorShiftRng = SeedableRng::from_seed(real);
        rng.random()
    }
}

impl NoiseHasher for PermutationTable {
    fn hash(&self, to_hash: &[i32]) -> usize {
        let index = to_hash
            .iter()
            .map(|&a| (a & 0xff) as usize)
            .reduce(|a, b| self.values[a] as usize ^ b)
            .unwrap();
        self.values[index] as usize
    }
}

impl fmt::Debug for PermutationTable {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { write!(f, "PermutationTable {{ .. }}") }
}

#[inline(always)]
#[rustfmt::skip]
pub(crate) fn grad2(index: usize) -> Vec2 {
    // Vectors are combinations of -1, 0, and 1
    // Precompute the normalized element
    const DIAG : f32 = FRAC_1_SQRT_2;

    Vec2::from_array(match index % 8 {
        0 => [  1.0,   0.0],
        1 => [ -1.0,   0.0],
        2 => [  0.0,   1.0],
        3 => [  0.0,  -1.0],
        4 => [ DIAG,  DIAG],
        5 => [-DIAG,  DIAG],
        6 => [ DIAG, -DIAG],
        7 => [-DIAG, -DIAG],
        _ => panic!("Attempt to access gradient {} of 8", index % 8),
    })
}

#[inline(always)]
#[rustfmt::skip]
pub(crate) fn grad3(index: usize) -> Vec3 {
    // Vectors are combinations of -1, 0, and 1
    // Precompute the normalized elements
    const DIAG : f32 = FRAC_1_SQRT_2;
    const DIAG2 : f32 = 0.577_350_269_189_625_8;

    Vec3::from_array(match index % 32 {
        // 12 edges repeated twice then 8 corners
        0  | 12 => [  DIAG,   DIAG,    0.0],
        1  | 13 => [ -DIAG,   DIAG,    0.0],
        2  | 14 => [  DIAG,  -DIAG,    0.0],
        3  | 15 => [ -DIAG,  -DIAG,    0.0],
        4  | 16 => [  DIAG,    0.0,   DIAG],
        5  | 17 => [ -DIAG,    0.0,   DIAG],
        6  | 18 => [  DIAG,    0.0,  -DIAG],
        7  | 19 => [ -DIAG,    0.0,  -DIAG],
        8  | 20 => [   0.0,   DIAG,   DIAG],
        9  | 21 => [   0.0,  -DIAG,   DIAG],
        10 | 22 => [   0.0,   DIAG,  -DIAG],
        11 | 23 => [   0.0,  -DIAG,  -DIAG],
        24      => [ DIAG2,  DIAG2,  DIAG2],
        25      => [-DIAG2,  DIAG2,  DIAG2],
        26      => [ DIAG2, -DIAG2,  DIAG2],
        27      => [-DIAG2, -DIAG2,  DIAG2],
        28      => [ DIAG2,  DIAG2, -DIAG2],
        29      => [-DIAG2,  DIAG2, -DIAG2],
        30      => [ DIAG2, -DIAG2, -DIAG2],
        31      => [-DIAG2, -DIAG2, -DIAG2],
        _       => panic!("Attempt to access gradient {} of 32", index % 32),
    })
}

#[inline(always)]
#[rustfmt::skip]
pub(crate) fn grad4(index: usize) -> Vec4 {
    // Vectors are combinations of -1, 0, and 1
    // Precompute the normalized elements
    const DIAG : f32 = 0.577_350_269_189_625_8;
    const DIAG2 : f32 = 0.5;

    Vec4::from_array(match index % 64 {
        // 32 edges then 16 corners repeated twice
        0       => [   0.0,   DIAG,   DIAG,   DIAG],
        1       => [   0.0,   DIAG,   DIAG,  -DIAG],
        2       => [   0.0,   DIAG,  -DIAG,   DIAG],
        3       => [   0.0,   DIAG,  -DIAG,  -DIAG],
        4       => [   0.0,  -DIAG,   DIAG,   DIAG],
        5       => [   0.0,  -DIAG,   DIAG,  -DIAG],
        6       => [   0.0,  -DIAG,  -DIAG,   DIAG],
        7       => [   0.0,  -DIAG,  -DIAG,  -DIAG],
        8       => [  DIAG,    0.0,   DIAG,   DIAG],
        9       => [  DIAG,    0.0,   DIAG,  -DIAG],
        10      => [  DIAG,    0.0,  -DIAG,   DIAG],
        11      => [  DIAG,    0.0,  -DIAG,  -DIAG],
        12      => [ -DIAG,    0.0,   DIAG,   DIAG],
        13      => [ -DIAG,    0.0,   DIAG,  -DIAG],
        14      => [ -DIAG,    0.0,  -DIAG,   DIAG],
        15      => [ -DIAG,    0.0,  -DIAG,  -DIAG],
        16      => [  DIAG,   DIAG,    0.0,   DIAG],
        17      => [  DIAG,   DIAG,    0.0,  -DIAG],
        18      => [  DIAG,  -DIAG,    0.0,   DIAG],
        19      => [  DIAG,  -DIAG,    0.0,  -DIAG],
        20      => [ -DIAG,   DIAG,    0.0,   DIAG],
        21      => [ -DIAG,   DIAG,    0.0,  -DIAG],
        22      => [ -DIAG,  -DIAG,    0.0,   DIAG],
        23      => [ -DIAG,  -DIAG,    0.0,  -DIAG],
        24      => [  DIAG,   DIAG,   DIAG,    0.0],
        25      => [  DIAG,   DIAG,  -DIAG,    0.0],
        26      => [  DIAG,  -DIAG,   DIAG,    0.0],
        27      => [  DIAG,  -DIAG,  -DIAG,    0.0],
        28      => [ -DIAG,   DIAG,   DIAG,    0.0],
        29      => [ -DIAG,   DIAG,  -DIAG,    0.0],
        30      => [ -DIAG,  -DIAG,   DIAG,    0.0],
        31      => [ -DIAG,  -DIAG,  -DIAG,    0.0],
        32 | 48 => [ DIAG2,  DIAG2,  DIAG2,  DIAG2],
        33 | 49 => [-DIAG2,  DIAG2,  DIAG2,  DIAG2],
        34 | 50 => [ DIAG2, -DIAG2,  DIAG2,  DIAG2],
        35 | 51 => [-DIAG2, -DIAG2,  DIAG2,  DIAG2],
        36 | 52 => [ DIAG2,  DIAG2, -DIAG2,  DIAG2],
        37 | 53 => [-DIAG2,  DIAG2, -DIAG2,  DIAG2],
        38 | 54 => [ DIAG2,  DIAG2,  DIAG2, -DIAG2],
        39 | 55 => [-DIAG2,  DIAG2,  DIAG2, -DIAG2],
        40 | 56 => [ DIAG2, -DIAG2, -DIAG2,  DIAG2],
        41 | 57 => [-DIAG2, -DIAG2, -DIAG2,  DIAG2],
        42 | 58 => [ DIAG2, -DIAG2,  DIAG2, -DIAG2],
        43 | 59 => [-DIAG2, -DIAG2,  DIAG2, -DIAG2],
        44 | 60 => [ DIAG2,  DIAG2, -DIAG2, -DIAG2],
        45 | 61 => [-DIAG2,  DIAG2, -DIAG2, -DIAG2],
        46 | 62 => [ DIAG2, -DIAG2, -DIAG2, -DIAG2],
        47 | 63 => [-DIAG2, -DIAG2, -DIAG2, -DIAG2],
        _       => panic!("Attempt to access gradient {} of 64", index % 64),
    })
}

// Skew Value
//
//     sqrt(n + 1) - 1
// F = ---------------
//            n
fn skew_factor<F>(n: usize) -> F
where
    F: Float,
{
    let n: F = NumCast::from(n).unwrap();

    ((n + F::one()).sqrt() - F::one()) / n
}

//  Unskew Value
//
//     1 - 1 / sqrt(n + 1)
// G = -------------------
//             n
fn unskew_factor<F>(n: usize) -> F
where
    F: Float,
{
    let n: F = NumCast::from(n).unwrap();

    (F::one() - (F::one() / (n + F::one()).sqrt())) / n
}

/// The simplex noise code was adapted from code by Stefan Gustavson,
/// http://staffwww.itn.liu.se/~stegu/aqsis/aqsis-newnoise/sdnoise1234.c
///
/// This is Stefan Gustavson's original copyright notice:
///
/// /* sdnoise1234, Simplex noise with true analytic
///  * derivative in 1D to 4D.
///  *
///  * Copyright © 2003-2011, Stefan Gustavson
///  *
///  * Contact: stefan.gustavson@gmail.com
///  *
///  * This library is public domain software, released by the author
///  * into the public domain in February 2011. You may do anything
///  * you like with it. You may even remove all attributions,
///  * but of course I'd appreciate it if you kept my name somewhere.
///  *
///  * This library is distributed in the hope that it will be useful,
///  * but WITHOUT ANY WARRANTY; without even the implied warranty of
///  * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
///  * General Public License for more details.
///
///  */
#[inline(always)]
pub fn simplex_2d<NH>(point: Vec2, hasher: &NH) -> (f32, [f32; 2])
where
    NH: NoiseHasher + ?Sized,
{
    let skew_factor: f32 = skew_factor(2);
    let unskew_factor: f32 = unskew_factor(2);

    // Skew the input space to determine which simplex cell we're in
    let skew = point.element_sum() * skew_factor;
    let skewed = point + skew;
    let cell = skewed.floor_to_i32();
    let floor = cell.numcast().unwrap();

    let unskew: f32 = floor.element_sum() * unskew_factor;
    // Unskew the cell origin back to (x,y) space
    let unskewed = floor - unskew;
    // The x,y distances from the cell origin
    let offset1 = point - unskewed;

    // For the 2D case, the simplex shape is an equilateral triangle.
    // Determine which simplex we are in.
    let order = if offset1.x > offset1.y {
        // Offsets for second (middle) corner of simplex in (i,j) coords
        // lower triangle, XY order: (0,0)->(1,0)->(1,1)
        Vec2::new(1.0, 0.0)
    } else {
        // upper triangle, YX order: (0,0)->(0,1)->(1,1)
        Vec2::new(0.0, 1.0)
    };

    // A step of (1,0) in (i,j) means a step of (1-c,-c) in (x,y), and
    // a step of (0,1) in (i,j) means a step of (-c,1-c) in (x,y), where
    // c = (3-sqrt(3))/6

    // Offsets for middle corner in (x,y) unskewed coords
    let offset2 = offset1 - order + unskew_factor;
    // Offsets for last corner in (x,y) unskewed coords
    let offset3 = offset1 - 1.0 + 2.0 * unskew_factor;

    // Calculate gradient indexes for each corner
    let gi0 = hasher.hash(&cell.to_array());
    let gi1 = hasher.hash(&(cell + order.numcast().unwrap()).to_array());
    let gi2 = hasher.hash(&(cell + 1).to_array());

    struct SurfletComponents {
        value:    f32,
        t:        f32,
        t2:       f32,
        t4:       f32,
        gradient: Vec2,
    }

    #[inline(always)]
    fn surflet(gradient_index: usize, point: Vec2) -> SurfletComponents {
        let t = 1.0 - point.length_squared() * 2.0;

        if t > 0.0 {
            let gradient = grad2(gradient_index);
            let t2 = t * t;
            let t4 = t2 * t2;

            SurfletComponents { value: (2.0 * t2 + t4) * point.dot(gradient), t, t2, t4, gradient }
        } else {
            // No influence
            SurfletComponents {
                value:    0.0,
                t:        0.0,
                t2:       0.0,
                t4:       0.0,
                gradient: Vec2::ZERO,
            }
        }
    }

    // Calculate the contribution from the three corners
    let corner0 = surflet(gi0, offset1);
    let corner1 = surflet(gi1, offset2);
    let corner2 = surflet(gi2, offset3);

    // Add contributions from each corner to get the final noise value.
    // The result is scaled to return values in the interval [-1, 1].
    let noise = corner0.value + corner1.value + corner2.value;

    // A straight, unoptimised calculation would be like:
    //   dnoise_dx = -8.0 * t20 * t0 * x0 * ( gx0 * x0 + gy0 * y0 ) + t40 * gx0;
    //   dnoise_dy = -8.0 * t20 * t0 * y0 * ( gx0 * x0 + gy0 * y0 ) + t40 * gy0;
    //   dnoise_dx += -8.0 * t21 * t1 * x1 * ( gx1 * x1 + gy1 * y1 ) + t41 * gx1;
    //   dnoise_dy += -8.0 * t21 * t1 * y1 * ( gx1 * x1 + gy1 * y1 ) + t41 * gy1;
    //   dnoise_dx += -8.0 * t22 * t2 * x2 * ( gx2 * x2 + gy2 * y2 ) + t42 * gx2;
    //   dnoise_dy += -8.0 * t22 * t2 * y2 * ( gx2 * x2 + gy2 * y2 ) + t42 * gy2;
    //
    let mut dnoise = offset1 + corner0.t2 * corner0.t * corner0.gradient.dot(offset1);
    dnoise += offset2 * corner1.t2 * corner1.t * corner1.gradient.dot(offset2);
    dnoise += offset3 * corner2.t2 * corner2.t * corner2.gradient.dot(offset3);

    dnoise *= -8.0;

    dnoise += corner0.gradient * corner0.t4
        + corner1.gradient * corner1.t4
        + corner2.gradient * corner2.t4;

    (noise, dnoise.into())
}

#[inline(always)]
pub fn simplex_3d<NH>(point: Vec3, hasher: &NH) -> (f32, [f32; 3])
where
    NH: NoiseHasher + ?Sized,
{
    let skew_factor: f32 = skew_factor(3);
    let unskew_factor: f32 = unskew_factor(3);

    /* Skew the input space to determine which simplex cell we're in */
    // let skew = (x + y + z) * f3; /* Very nice and simple skew factor for 3D */
    let skew = point.element_sum() * skew_factor;
    let skewed = point + skew;
    let cell = skewed.floor_to_i32();
    let floor = cell.numcast().unwrap();

    let unskew: f32 = floor.element_sum() * unskew_factor;
    /* Unskew the cell origin back to (x,y,z) space */
    let unskewed = floor - unskew;
    /* The x,y,z distances from the cell origin */
    let offset1 = point - unskewed;

    /* For the 3D case, the simplex shape is a slightly irregular tetrahedron.
     * Determine which simplex we are in. */
    /* TODO: This code would benefit from a backport from the GLSL version! */
    let (order1, order2): (IVec3, IVec3) = if offset1.x >= offset1.y {
        if offset1.y >= offset1.z {
            /* X Y Z order */
            (IVec3::new(1, 0, 0), IVec3::new(1, 1, 0))
        } else if offset1.x >= offset1.z {
            /* X Z Y order */
            (IVec3::new(1, 0, 0), IVec3::new(1, 0, 1))
        } else {
            /* Z X Y order */
            (IVec3::new(0, 0, 1), IVec3::new(1, 0, 1))
        }
    } else {
        // x0<y0
        if offset1.y < offset1.z {
            /* Z Y X order */
            (IVec3::new(0, 0, 1), IVec3::new(0, 1, 1))
        } else if offset1.x < offset1.z {
            /* Y Z X order */
            (IVec3::new(0, 1, 0), IVec3::new(0, 1, 1))
        } else {
            /* Y X Z order */
            (IVec3::new(0, 1, 0), IVec3::new(1, 1, 0))
        }
    };

    /* A step of (1,0,0) in (i,j,k) means a step of (1-c,-c,-c) in (x,y,z),
     * a step of (0,1,0) in (i,j,k) means a step of (-c,1-c,-c) in (x,y,z), and
     * a step of (0,0,1) in (i,j,k) means a step of (-c,-c,1-c) in (x,y,z), where
     * c = 1/6.   */

    let offset2 = offset1 - order1.numcast().unwrap() + unskew_factor;
    let offset3 = offset1 - order2.numcast().unwrap() + 2.0 * unskew_factor;
    let offset4 = offset1 - Vec3::ONE + 3.0 * unskew_factor;

    // Calculate gradient indexes for each corner
    let gi0 = hasher.hash(&cell.to_array());
    let gi1 = hasher.hash(&(cell + order1).to_array());
    let gi2 = hasher.hash(&(cell + order2).to_array());
    let gi3 = hasher.hash(&(cell + 1).to_array());

    struct SurfletComponents {
        value:    f32,
        t:        f32,
        t2:       f32,
        t4:       f32,
        gradient: Vec3,
    }

    fn surflet(gradient_index: usize, point: Vec3) -> SurfletComponents {
        let t = 1.0 - point.length_squared() * 2.0;

        if t > 0.0 {
            let gradient = grad3(gradient_index);
            let t2 = t * t;
            let t4 = t2 * t2;

            SurfletComponents { value: (2.0 * t2 + t4) * point.dot(gradient), t, t2, t4, gradient }
        } else {
            // No influence
            SurfletComponents {
                value:    0.0,
                t:        0.0,
                t2:       0.0,
                t4:       0.0,
                gradient: Vec3::ZERO,
            }
        }
    }

    /* Calculate the contribution from the four corners */
    let corner0 = surflet(gi0, offset1);
    let corner1 = surflet(gi1, offset2);
    let corner2 = surflet(gi2, offset3);
    let corner3 = surflet(gi3, offset4);

    /*  Add contributions from each corner to get the final noise value.
     * The result is scaled to return values in the range [-1,1] */
    let noise = corner0.value + corner1.value + corner2.value + corner3.value;

    /*  A straight, unoptimised calculation would be like:
     *    dnoise_dx = -8.0 * t20 * t0 * x0 * dot(gx0, gy0, gz0, x0, y0, z0) + t40 * gx0;
     *    dnoise_dy = -8.0 * t20 * t0 * y0 * dot(gx0, gy0, gz0, x0, y0, z0) + t40 * gy0;
     *    dnoise_dz = -8.0 * t20 * t0 * z0 * dot(gx0, gy0, gz0, x0, y0, z0) + t40 * gz0;
     *    dnoise_dx += -8.0 * t21 * t1 * x1 * dot(gx1, gy1, gz1, x1, y1, z1) + t41 * gx1;
     *    dnoise_dy += -8.0 * t21 * t1 * y1 * dot(gx1, gy1, gz1, x1, y1, z1) + t41 * gy1;
     *    dnoise_dz += -8.0 * t21 * t1 * z1 * dot(gx1, gy1, gz1, x1, y1, z1) + t41 * gz1;
     *    dnoise_dx += -8.0 * t22 * t2 * x2 * dot(gx2, gy2, gz2, x2, y2, z2) + t42 * gx2;
     *    dnoise_dy += -8.0 * t22 * t2 * y2 * dot(gx2, gy2, gz2, x2, y2, z2) + t42 * gy2;
     *    dnoise_dz += -8.0 * t22 * t2 * z2 * dot(gx2, gy2, gz2, x2, y2, z2) + t42 * gz2;
     *    dnoise_dx += -8.0 * t23 * t3 * x3 * dot(gx3, gy3, gz3, x3, y3, z3) + t43 * gx3;
     *    dnoise_dy += -8.0 * t23 * t3 * y3 * dot(gx3, gy3, gz3, x3, y3, z3) + t43 * gy3;
     *    dnoise_dz += -8.0 * t23 * t3 * z3 * dot(gx3, gy3, gz3, x3, y3, z3) + t43 * gz3;
     */
    let mut dnoise = offset1 * corner0.t2 * corner0.t * corner0.gradient.dot(offset1);
    dnoise += offset2 * corner1.t2 * corner1.t * corner1.gradient.dot(offset2);
    dnoise += offset3 * corner2.t2 * corner2.t * corner2.gradient.dot(offset3);
    dnoise += offset4 * corner3.t2 * corner3.t * corner3.gradient.dot(offset4);

    dnoise *= -8.0;

    dnoise += corner0.gradient * corner0.t4
        + corner1.gradient * corner1.t4
        + corner2.gradient * corner2.t4
        + corner3.gradient * corner3.t4;

    (noise, dnoise.into())
}

#[inline(always)]
pub fn simplex_4d<NH>(point: Vec4, hasher: &NH) -> (f32, [f32; 4])
where
    NH: NoiseHasher + ?Sized,
{
    let skew_factor: f32 = skew_factor(4);
    let unskew_factor: f32 = unskew_factor(4);

    // Skew the (x,y,z,w) space to determine which cell of 24 simplices we're in
    // Factor for 4D skewing
    let skew = point.element_sum() * skew_factor;
    let skewed = point + skew;
    let cell: IVec4 = skewed.floor_to_i32();
    let floor = cell.numcast().unwrap();

    // Factor for 4D unskewing
    let unskew: f32 = floor.element_sum() * unskew_factor;
    // Unskew the cell origin back to (x,y,z,w) space
    let unskewed = floor - unskew;
    // The x,y,z,w distances from the cell origin
    let offset1 = point - unskewed;

    // For the 4D case, the simplex is a 4D shape I won't even try to describe.
    // To find out which of the 24 possible simplices we're in, we need to
    // determine the magnitude ordering of x0, y0, z0 and w0.
    // The method below is a reasonable way of finding the ordering of x,y,z,w
    // and then find the correct traversal order for the simplex we're in.
    // First, six pair-wise comparisons are performed between each possible pair
    // of the four coordinates, and then the results are used to add up binary
    // bits for an integer index into a precomputed lookup table, simplex[].
    let c1 = (offset1.x > offset1.y) as usize * 32;
    let c2 = (offset1.x > offset1.z) as usize * 16;
    let c3 = (offset1.y > offset1.z) as usize * 8;
    let c4 = (offset1.x > offset1.w) as usize * 4;
    let c5 = (offset1.y > offset1.w) as usize * 2;
    let c6 = (offset1.z > offset1.w) as usize;
    let c = c1 | c2 | c3 | c4 | c5 | c6; // '|' is mostly faster than '+'

    // simplex[c] is a 4-vector with the numbers 0, 1, 2 and 3 in some order.
    // Many values of c will never occur, since e.g. x>y>z>w makes x<z, y<w and x<w
    // impossible. Only the 24 indices which have non-zero entries make any sense.
    // We use a thresholding to set the coordinates in turn from the largest magnitude.
    // The number 3 in the "simplex" array is at the position of the largest coordinate.
    let order1 = IVec4::from_array(SIMPLEX[c].map(|n| if n >= 3 { 1 } else { 0 }));
    // The number 2 in the "simplex" array is at the second largest coordinate.
    let order2 = IVec4::from_array(SIMPLEX[c].map(|n| if n >= 2 { 1 } else { 0 }));
    // The number 1 in the "simplex" array is at the second smallest coordinate.
    let order3 = IVec4::from_array(SIMPLEX[c].map(|n| if n >= 1 { 1 } else { 0 }));
    // The fifth corner has all coordinate offsets = 1, so no need to look that up.

    // Offsets for second corner in (x,y,z,w) coords
    let offset2 = offset1 - order1.numcast().unwrap() + unskew_factor;
    // Offsets for third corner in (x,y,z,w) coords
    let offset3 = offset1 - order2.numcast().unwrap() + 2.0 * unskew_factor;
    // Offsets for fourth corner in (x,y,z,w) coords
    let offset4 = offset1 - order3.numcast().unwrap() + 3.0 * unskew_factor;
    // Offsets for last corner in (x,y,z,w) coords
    let offset5 = offset1 - 1.0 + 4.0 * unskew_factor;

    // Calculate gradient indexes for each corner
    let gi0 = hasher.hash(&cell.to_array());
    let gi1 = hasher.hash(&(cell + order1).to_array());
    let gi2 = hasher.hash(&(cell + order2).to_array());
    let gi3 = hasher.hash(&(cell + order3).to_array());
    let gi4 = hasher.hash(&(cell + 1).to_array());

    struct SurfletComponents {
        value:    f32,
        t:        f32,
        t2:       f32,
        t4:       f32,
        gradient: Vec4,
    }

    fn surflet(gradient_index: usize, point: Vec4) -> SurfletComponents {
        let t = 1.0 - point.length_squared() * 2.0;

        if t > 0.0 {
            let gradient = grad4(gradient_index);
            let t2 = t * t;
            let t4 = t2 * t2;

            SurfletComponents { value: (2.0 * t2 + t4) * point.dot(gradient), t, t2, t4, gradient }
        } else {
            // No influence
            SurfletComponents {
                value:    0.0,
                t:        0.0,
                t2:       0.0,
                t4:       0.0,
                gradient: Vec4::ZERO,
            }
        }
    }

    /* Calculate the contribution from the five corners */
    let corner1 = surflet(gi0, offset1);
    let corner2 = surflet(gi1, offset2);
    let corner3 = surflet(gi2, offset3);
    let corner4 = surflet(gi3, offset4);
    let corner5 = surflet(gi4, offset5);

    // Sum up and scale the result to cover the range [-1,1]
    let noise = corner1.value + corner2.value + corner3.value + corner4.value + corner5.value;

    /*  A straight, unoptimised calculation would be like:
     *    dnoise_dx = -8.0 * t20 * t0 * x0 * dot(gx0, gy0, gz0, gw0, x0, y0, z0, w0) + t40 * gx0;
     *    dnoise_dy = -8.0 * t20 * t0 * y0 * dot(gx0, gy0, gz0, gw0, x0, y0, z0, w0) + t40 * gy0;
     *    dnoise_dz = -8.0 * t20 * t0 * z0 * dot(gx0, gy0, gz0, gw0, x0, y0, z0, w0) + t40 * gz0;
     *    dnoise_dw = -8.0 * t20 * t0 * w0 * dot(gx0, gy0, gz0, gw0, x0, y0, z0, w0) + t40 * gw0;
     *    dnoise_dx += -8.0 * t21 * t1 * x1 * dot(gx1, gy1, gz1, gw1, x1, y1, z1, w1) + t41 * gx1;
     *    dnoise_dy += -8.0 * t21 * t1 * y1 * dot(gx1, gy1, gz1, gw1, x1, y1, z1, w1) + t41 * gy1;
     *    dnoise_dz += -8.0 * t21 * t1 * z1 * dot(gx1, gy1, gz1, gw1, x1, y1, z1, w1) + t41 * gz1;
     *    dnoise_dw += -8.0 * t21 * t1 * w1 * dot(gx1, gy1, gz1, gw1, x1, y1, z1, w1) + t41 * gw1;
     *    dnoise_dx += -8.0 * t22 * t2 * x2 * dot(gx2, gy2, gz2, gw2, x2, y2, z2, w2) + t42 * gx2;
     *    dnoise_dy += -8.0 * t22 * t2 * y2 * dot(gx2, gy2, gz2, gw2, x2, y2, z2, w2) + t42 * gy2;
     *    dnoise_dz += -8.0 * t22 * t2 * z2 * dot(gx2, gy2, gz2, gw2, x2, y2, z2, w2) + t42 * gz2;
     *    dnoise_dw += -8.0 * t22 * t2 * w2 * dot(gx2, gy2, gz2, gw2, x2, y2, z2, w2) + t42 * gw2;
     *    dnoise_dx += -8.0 * t23 * t3 * x3 * dot(gx3, gy3, gz3, gw3, x3, y3, z3, w3) + t43 * gx3;
     *    dnoise_dy += -8.0 * t23 * t3 * y3 * dot(gx3, gy3, gz3, gw3, x3, y3, z3, w3) + t43 * gy3;
     *    dnoise_dz += -8.0 * t23 * t3 * z3 * dot(gx3, gy3, gz3, gw3, x3, y3, z3, w3) + t43 * gz3;
     *    dnoise_dw += -8.0 * t23 * t3 * w3 * dot(gx3, gy3, gz3, gw3, x3, y3, z3, w3) + t43 * gw3;
     *    dnoise_dx += -8.0 * t24 * t4 * x4 * dot(gx4, gy4, gz4, gw4, x4, y4, z4, w4) + t44 * gx4;
     *    dnoise_dy += -8.0 * t24 * t4 * y4 * dot(gx4, gy4, gz4, gw4, x4, y4, z4, w4) + t44 * gy4;
     *    dnoise_dz += -8.0 * t24 * t4 * z4 * dot(gx4, gy4, gz4, gw4, x4, y4, z4, w4) + t44 * gz4;
     *    dnoise_dw += -8.0 * t24 * t4 * w4 * dot(gx4, gy4, gz4, gw4, x4, y4, z4, w4) + t44 * gw4;
     */
    let mut dnoise = offset1 * corner1.t2 * corner1.t * corner1.gradient.dot(offset1);
    dnoise += offset2 * corner2.t2 * corner2.t * corner2.gradient.dot(offset2);
    dnoise += offset3 * corner3.t2 * corner3.t * corner3.gradient.dot(offset3);
    dnoise += offset4 * corner4.t2 * corner4.t * corner4.gradient.dot(offset4);
    dnoise += offset5 * corner5.t2 * corner5.t * corner5.gradient.dot(offset5);

    dnoise *= -8.0;

    dnoise += corner1.gradient * corner1.t4
        + corner2.gradient * corner2.t4
        + corner3.gradient * corner3.t4
        + corner4.gradient * corner4.t4
        + corner5.gradient * corner5.t4;

    (noise, dnoise.into())
}

// A lookup table to traverse the simplex around a given point in 4D.
// Details can be found where this table is used, in the 4D noise method.
/* TODO: This should not be required, backport it from Bill's GLSL code! */
#[rustfmt::skip]
const SIMPLEX: [[u8; 4]; 64] = [
    [0, 1, 2, 3], [0, 1, 3, 2], [0, 0, 0, 0], [0, 2, 3, 1], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [1, 2, 3, 0],
    [0, 2, 1, 3], [0, 0, 0, 0], [0, 3, 1, 2], [0, 3, 2, 1], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [1, 3, 2, 0],
    [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0],
    [1, 2, 0, 3], [0, 0, 0, 0], [1, 3, 0, 2], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [2, 3, 0, 1], [2, 3, 1, 0],
    [1, 0, 2, 3], [1, 0, 3, 2], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [2, 0, 3, 1], [0, 0, 0, 0], [2, 1, 3, 0],
    [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0],
    [2, 0, 1, 3], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [3, 0, 1, 2], [3, 0, 2, 1], [0, 0, 0, 0], [3, 1, 2, 0],
    [2, 1, 0, 3], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [3, 1, 0, 2], [0, 0, 0, 0], [3, 2, 0, 1], [3, 2, 1, 0],
];

// Helper functions to polyfill noise-rs vectors for glam vectors

trait VectorExt {
    type FloorToI32;
    fn floor_to_i32(self) -> Self::FloorToI32;
}

impl VectorExt for Vec2 {
    type FloorToI32 = IVec2;
    fn floor_to_i32(self) -> Self::FloorToI32 {
        IVec2::new(self.x.floor() as i32, self.y.floor() as i32)
    }
}

impl VectorExt for Vec3 {
    type FloorToI32 = IVec3;
    fn floor_to_i32(self) -> Self::FloorToI32 {
        IVec3::new(self.x.floor() as i32, self.y.floor() as i32, self.z.floor() as i32)
    }
}

impl VectorExt for Vec4 {
    type FloorToI32 = IVec4;
    fn floor_to_i32(self) -> Self::FloorToI32 {
        IVec4::new(
            self.x.floor() as i32,
            self.y.floor() as i32,
            self.z.floor() as i32,
            self.w.floor() as i32,
        )
    }
}

trait NumCastVector {
    type NumCast;
    fn numcast(self) -> Option<Self::NumCast>;
}

macro_rules! impl_numcast_vector {
    ($from:ty, $to:ty, ($($fields:ident),*)) => {
        impl NumCastVector for $from {
            type NumCast = $to;
            fn numcast(self) -> Option<$to> {
                Some(<$to>::new(
                    $(NumCast::from(self.$fields)?,)*
                ))
            }
        }
    };
}

impl_numcast_vector!(IVec2, Vec2, (x, y));
impl_numcast_vector!(Vec2, IVec2, (x, y));
impl_numcast_vector!(IVec3, Vec3, (x, y, z));
impl_numcast_vector!(Vec3, IVec3, (x, y, z));
impl_numcast_vector!(IVec4, Vec4, (x, y, z, w));
impl_numcast_vector!(Vec4, IVec4, (x, y, z, w));
impl_numcast_vector!(U8Vec4, Vec4, (x, y, z, w));
